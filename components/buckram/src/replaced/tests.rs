use super::*;

fn limits(sizes: [Option<f32>; 4]) -> (BlockDimensions<Option<f32>>, BlockDimensions<Option<f32>>) {
    let [min_width, max_width, min_height, max_height] = sizes;
    (
        BlockDimensions::new(min_width, min_height),
        BlockDimensions::new(max_width, max_height),
    )
}

fn natural(width: f32, height: f32) -> ReplacedBox {
    ReplacedBox {
        natural: PhysicalSize { width, height },
        ratio: BoxRatio::of_content(width / height),
        ..ReplacedBox::default()
    }
}

fn used(replaced: ReplacedBox) -> (f32, f32) {
    let size = replaced.content_size();
    (size.width, size.height)
}

#[test]
fn natural_sizes_meet_both_limits_as_the_box_sizing_replaced_tests_ask() {
    let cases: &[(&str, f32, f32, f32, [Option<f32>; 4])] = &[
        ("001", 75.0, 75.0, 10.0, [None, None, None, None]),
        (
            "001",
            75.0,
            75.0,
            10.0,
            [Some(70.0), Some(115.0), Some(55.0), Some(130.0)],
        ),
        (
            "001",
            150.0,
            150.0,
            10.0,
            [None, Some(85.0), Some(70.0), None],
        ),
        (
            "001",
            300.0,
            150.0,
            10.0,
            [None, Some(85.0), Some(85.0), None],
        ),
        (
            "001",
            25.0,
            25.0,
            10.0,
            [Some(85.0), None, None, Some(110.0)],
        ),
        (
            "001",
            25.0,
            50.0,
            10.0,
            [Some(85.0), None, None, Some(85.0)],
        ),
        (
            "001",
            150.0,
            150.0,
            10.0,
            [Some(70.0), None, None, Some(85.0)],
        ),
        (
            "001",
            150.0,
            300.0,
            10.0,
            [Some(85.0), None, None, Some(85.0)],
        ),
        (
            "001",
            25.0,
            25.0,
            10.0,
            [None, Some(110.0), Some(85.0), None],
        ),
        (
            "001",
            50.0,
            25.0,
            10.0,
            [None, Some(85.0), Some(85.0), None],
        ),
        (
            "001",
            300.0,
            375.0,
            10.0,
            [Some(85.0), Some(160.0), None, Some(85.0)],
        ),
        (
            "001",
            250.0,
            250.0,
            10.0,
            [Some(35.0), Some(235.0), None, Some(85.0)],
        ),
        (
            "001",
            375.0,
            300.0,
            10.0,
            [None, Some(85.0), Some(85.0), Some(160.0)],
        ),
        (
            "001",
            250.0,
            250.0,
            10.0,
            [None, Some(85.0), Some(35.0), Some(235.0)],
        ),
        (
            "001",
            25.0,
            25.0,
            10.0,
            [Some(60.0), Some(110.0), Some(85.0), None],
        ),
        (
            "001",
            50.0,
            25.0,
            10.0,
            [Some(65.0), Some(85.0), Some(85.0), None],
        ),
        (
            "001",
            25.0,
            25.0,
            10.0,
            [Some(85.0), None, Some(60.0), Some(110.0)],
        ),
        (
            "001",
            25.0,
            50.0,
            10.0,
            [Some(85.0), None, Some(65.0), Some(85.0)],
        ),
        (
            "001",
            50.0,
            100.0,
            10.0,
            [Some(85.0), None, None, Some(85.0)],
        ),
        (
            "001",
            100.0,
            50.0,
            10.0,
            [None, Some(85.0), Some(85.0), None],
        ),
        ("002", 75.0, 75.0, 20.0, [None, None, None, None]),
        (
            "002",
            75.0,
            75.0,
            20.0,
            [Some(80.0), Some(125.0), Some(65.0), Some(140.0)],
        ),
        (
            "002",
            150.0,
            150.0,
            20.0,
            [None, Some(95.0), Some(80.0), None],
        ),
        (
            "002",
            300.0,
            150.0,
            20.0,
            [None, Some(95.0), Some(95.0), None],
        ),
        (
            "002",
            25.0,
            25.0,
            20.0,
            [Some(95.0), None, None, Some(120.0)],
        ),
        (
            "002",
            25.0,
            50.0,
            20.0,
            [Some(95.0), None, None, Some(95.0)],
        ),
        (
            "002",
            150.0,
            150.0,
            20.0,
            [Some(80.0), None, None, Some(95.0)],
        ),
        (
            "002",
            150.0,
            300.0,
            20.0,
            [Some(95.0), None, None, Some(95.0)],
        ),
        (
            "002",
            25.0,
            25.0,
            20.0,
            [None, Some(120.0), Some(95.0), None],
        ),
        (
            "002",
            50.0,
            25.0,
            20.0,
            [None, Some(95.0), Some(95.0), None],
        ),
        (
            "002",
            300.0,
            375.0,
            20.0,
            [Some(95.0), Some(170.0), None, Some(95.0)],
        ),
        (
            "002",
            250.0,
            250.0,
            20.0,
            [Some(45.0), Some(245.0), None, Some(95.0)],
        ),
        (
            "002",
            375.0,
            300.0,
            20.0,
            [None, Some(95.0), Some(95.0), Some(170.0)],
        ),
        (
            "002",
            250.0,
            250.0,
            20.0,
            [None, Some(95.0), Some(45.0), Some(245.0)],
        ),
        (
            "002",
            25.0,
            25.0,
            20.0,
            [Some(70.0), Some(120.0), Some(95.0), None],
        ),
        (
            "002",
            50.0,
            25.0,
            20.0,
            [Some(75.0), Some(95.0), Some(95.0), None],
        ),
        (
            "002",
            25.0,
            25.0,
            20.0,
            [Some(95.0), None, Some(70.0), Some(120.0)],
        ),
        (
            "002",
            25.0,
            50.0,
            20.0,
            [Some(95.0), None, Some(75.0), Some(95.0)],
        ),
        (
            "002",
            50.0,
            100.0,
            20.0,
            [Some(95.0), None, None, Some(95.0)],
        ),
        (
            "002",
            100.0,
            50.0,
            20.0,
            [None, Some(95.0), Some(95.0), None],
        ),
        ("003", 75.0, 75.0, 0.0, [None, None, None, None]),
        (
            "003",
            75.0,
            75.0,
            0.0,
            [Some(60.0), Some(125.0), Some(45.0), Some(120.0)],
        ),
        (
            "003",
            150.0,
            150.0,
            0.0,
            [None, Some(75.0), Some(60.0), None],
        ),
        (
            "003",
            300.0,
            150.0,
            0.0,
            [None, Some(75.0), Some(75.0), None],
        ),
        (
            "003",
            25.0,
            25.0,
            0.0,
            [Some(75.0), None, None, Some(100.0)],
        ),
        ("003", 25.0, 50.0, 0.0, [Some(75.0), None, None, Some(75.0)]),
        (
            "003",
            150.0,
            150.0,
            0.0,
            [Some(60.0), None, None, Some(75.0)],
        ),
        (
            "003",
            150.0,
            300.0,
            0.0,
            [Some(75.0), None, None, Some(75.0)],
        ),
        (
            "003",
            25.0,
            25.0,
            0.0,
            [None, Some(100.0), Some(75.0), None],
        ),
        ("003", 50.0, 25.0, 0.0, [None, Some(75.0), Some(75.0), None]),
        (
            "003",
            300.0,
            375.0,
            0.0,
            [Some(75.0), Some(150.0), None, Some(75.0)],
        ),
        (
            "003",
            250.0,
            250.0,
            0.0,
            [Some(25.0), Some(225.0), None, Some(75.0)],
        ),
        (
            "003",
            375.0,
            300.0,
            0.0,
            [None, Some(75.0), Some(75.0), Some(150.0)],
        ),
        (
            "003",
            250.0,
            250.0,
            0.0,
            [None, Some(75.0), Some(25.0), Some(225.0)],
        ),
        (
            "003",
            25.0,
            25.0,
            0.0,
            [Some(50.0), Some(100.0), Some(75.0), None],
        ),
        (
            "003",
            50.0,
            25.0,
            0.0,
            [Some(55.0), Some(75.0), Some(75.0), None],
        ),
        (
            "003",
            25.0,
            25.0,
            0.0,
            [Some(75.0), None, Some(50.0), Some(100.0)],
        ),
        (
            "003",
            25.0,
            50.0,
            0.0,
            [Some(75.0), None, Some(55.0), Some(75.0)],
        ),
        (
            "003",
            50.0,
            100.0,
            0.0,
            [Some(75.0), None, None, Some(75.0)],
        ),
        (
            "003",
            100.0,
            50.0,
            0.0,
            [None, Some(75.0), Some(75.0), None],
        ),
    ];
    for (test, width, height, edges, sizes) in cases {
        let (minimum, maximum) = limits(sizes.map(|size| size.map(|size| size - edges)));
        let size = used(ReplacedBox {
            minimum,
            maximum,
            ..natural(*width, *height)
        });
        assert!(
            (size.0 - 75.0).abs() < 1e-3 && (size.1 - 75.0).abs() < 1e-3,
            "box-sizing-replaced-{test}: {width}x{height} with {sizes:?} gives {size:?}"
        );
    }
}

#[test]
fn a_specified_size_is_limited_before_the_ratio_gives_the_other_one() {
    let image = natural(200.0, 100.0);
    let by_width = ReplacedBox {
        preferred: BlockDimensions::new(Some(80.0), None),
        maximum: BlockDimensions::new(Some(50.0), None),
        ..image
    };
    assert_eq!(used(by_width), (50.0, 25.0));
    let by_height = ReplacedBox {
        preferred: BlockDimensions::new(None, Some(80.0)),
        maximum: BlockDimensions::new(Some(30.0), Some(20.0)),
        ..image
    };
    assert_eq!(used(by_height), (30.0, 20.0));
    let both = ReplacedBox {
        preferred: BlockDimensions::new(Some(80.0), Some(80.0)),
        maximum: BlockDimensions::new(Some(50.0), None),
        ..image
    };
    assert_eq!(used(both), (50.0, 80.0));
}

#[test]
fn a_box_without_a_ratio_limits_each_axis_alone() {
    let frame = ReplacedBox {
        ratio: None,
        maximum: BlockDimensions::new(Some(100.0), None),
        ..natural(300.0, 150.0)
    };
    assert_eq!(used(frame), (100.0, 150.0));
    let empty = ReplacedBox {
        ratio: BoxRatio::of_content(2.0),
        minimum: BlockDimensions::new(Some(10.0), None),
        ..ReplacedBox::default()
    };
    assert_eq!(used(empty), (10.0, 0.0));
}

#[test]
fn a_ratio_of_the_border_box_counts_the_edges() {
    let image = ReplacedBox {
        ratio: BoxRatio::new(1.0, crate::BlockBoxSizing::BorderBox),
        padding_border: PhysicalSize {
            width: 20.0,
            height: 0.0,
        },
        ..natural(80.0, 40.0)
    };
    assert_eq!(used(image), (80.0, 100.0));
    let by_height = ReplacedBox {
        preferred: BlockDimensions::new(None, Some(50.0)),
        ..image
    };
    assert_eq!(used(by_height), (30.0, 50.0));
}
