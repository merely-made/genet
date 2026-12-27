use super::*;
use crate::{BlockPosition, FlowLengthAuto, PhysicalSides};

fn input() -> PositionedBoxInput {
    PositionedBoxInput {
        containing_size: LogicalSize {
            inline: 200.0,
            block: 100.0,
        },
        static_rect: LogicalRect {
            inline_start: 24.0,
            block_start: 16.0,
            inline_size: 0.0,
            block_size: 0.0,
        },
        measured_size: LogicalSize {
            inline: 30.0,
            block: 20.0,
        },
        static_edges: PerAxis::default(),
        intrinsic: PerAxis::default(),
        scrolls: PerAxis::default(),
        replaced: None,
        is_table: false,
    }
}

fn positioned() -> BlockStyle {
    BlockStyle {
        position: BlockPosition::Absolute,
        ..BlockStyle::default()
    }
}

#[test]
fn explicit_insets_place_the_measured_border_box() {
    let mut style = positioned();
    style.inset.left = FlowLengthAuto::Value(FlowLength::px(40.0));
    style.inset.top = FlowLengthAuto::Value(FlowLength::px(12.0));

    assert_eq!(
        solve_positioned_box(style, input()).logical_rect,
        LogicalRect {
            inline_start: 40.0,
            block_start: 12.0,
            inline_size: 30.0,
            block_size: 20.0,
        }
    );
}

#[test]
fn auto_insets_keep_the_static_position() {
    assert_eq!(
        solve_positioned_box(positioned(), input()).logical_rect,
        LogicalRect {
            inline_start: 24.0,
            block_start: 16.0,
            inline_size: 30.0,
            block_size: 20.0,
        }
    );
}

#[test]
fn percentage_insets_resolve_against_their_own_axis() {
    let mut style = positioned();
    style.inset.top = FlowLengthAuto::Value(FlowLength::percent(1.0));
    style.inset.left = FlowLengthAuto::Value(FlowLength::percent(0.5));
    assert_eq!(
        solve_positioned_box(style, input()).logical_rect,
        LogicalRect {
            inline_start: 100.0,
            block_start: 100.0,
            inline_size: 30.0,
            block_size: 20.0,
        }
    );

    let mut style = positioned();
    style.inset.bottom = FlowLengthAuto::Value(FlowLength::percent(1.0));
    style.inset.right = FlowLengthAuto::Value(FlowLength::percent(0.0));
    assert_eq!(
        solve_positioned_box(style, input()).logical_rect,
        LogicalRect {
            inline_start: 170.0,
            block_start: -20.0,
            inline_size: 30.0,
            block_size: 20.0,
        },
        "bottom: 100% puts the box just above its containing block",
    );
}

#[test]
fn end_insets_solve_against_the_selected_containing_block() {
    let mut style = positioned();
    style.inset.right = FlowLengthAuto::Value(FlowLength::px(20.0));
    style.inset.bottom = FlowLengthAuto::Value(FlowLength::px(8.0));

    assert_eq!(
        solve_positioned_box(style, input()).logical_rect,
        LogicalRect {
            inline_start: 150.0,
            block_start: 72.0,
            inline_size: 30.0,
            block_size: 20.0,
        }
    );
}

#[test]
fn definite_size_distributes_automatic_margins_after_insets() {
    let mut style = positioned();
    style.size.width = BlockSizeValue::Length(FlowLength::px(100.0));
    style.inset.left = FlowLengthAuto::Value(FlowLength::ZERO);
    style.inset.right = FlowLengthAuto::Value(FlowLength::ZERO);
    style.margin.left = FlowLengthAuto::Auto;
    style.margin.right = FlowLengthAuto::Auto;

    let geometry = solve_positioned_box(style, input());
    assert_eq!(geometry.logical_rect.inline_start, 50.0);
    assert_eq!(geometry.logical_rect.inline_size, 100.0);
    assert_eq!(geometry.margin.inline_start, 50.0);
    assert_eq!(geometry.margin.inline_end, 50.0);
}

#[test]
fn definite_block_size_marks_a_changed_formatter_size_as_solved() {
    let mut style = positioned();
    style.size.height = BlockSizeValue::Length(FlowLength::percent(0.5));

    let geometry = solve_positioned_box(style, input());

    assert_eq!(geometry.logical_rect.block_size, 50.0);
    assert!(geometry.block_size_solved);
}

#[test]
fn automatic_size_keeps_automatic_margins_at_zero_for_static_fallback() {
    let mut style = positioned();
    style.margin.left = FlowLengthAuto::Auto;
    style.margin.right = FlowLengthAuto::Auto;

    let geometry = solve_positioned_box(style, input());
    assert_eq!(geometry.logical_rect.inline_start, 24.0);
    assert_eq!(geometry.margin.inline_start, 0.0);
    assert_eq!(geometry.margin.inline_end, 0.0);
}

#[test]
fn automatic_inline_size_uses_admitted_intrinsics_not_the_measured_fallback() {
    let mut style = positioned();
    style.inset.left = FlowLengthAuto::Value(FlowLength::px(10.0));
    let mut input = input();
    input.intrinsic.inline = IntrinsicSizes::new(40.0, 120.0);

    let geometry = solve_positioned_box(style, input);

    assert_eq!(geometry.logical_rect.inline_size, 120.0);
    assert_eq!(geometry.logical_rect.inline_start, 10.0);
}

#[test]
fn keyword_sizes_and_limits_come_from_the_content_and_ignore_box_sizing() {
    use crate::{BlockBoxSizing, BlockDimensions, BlockSizeValue::*, PhysicalSides};
    let mut input = input();
    input.intrinsic.inline = IntrinsicSizes::new(40.0, 120.0);
    let length = |px| Length(FlowLength::px(px));
    let none = BlockSizeValue::None;
    for box_sizing in [BlockBoxSizing::ContentBox, BlockBoxSizing::BorderBox] {
        for (width, least, most, expected) in [
            (MinContent, Auto, none, 50.0),
            (MaxContent, Auto, none, 130.0),
            (FitContent, Auto, none, 130.0),
            (length(0.0), MaxContent, none, 130.0),
            (length(400.0), Auto, MinContent, 50.0),
            (length(400.0), Auto, FitContent, 130.0),
        ] {
            let style = BlockStyle {
                size: BlockDimensions::new(width, Auto),
                min_size: BlockDimensions::new(least, Auto),
                max_size: BlockDimensions::new(most, none),
                padding: PhysicalSides::splat(FlowLength::px(5.0)),
                box_sizing,
                ..positioned()
            };
            let solved = solve_positioned_box(style, input).logical_rect.inline_size;
            assert_eq!(solved, expected, "{width:?} {least:?} {most:?}");
        }
    }
}

#[test]
fn automatic_inline_size_fills_between_definite_insets() {
    let mut style = positioned();
    style.inset.left = FlowLengthAuto::Value(FlowLength::px(10.0));
    style.inset.right = FlowLengthAuto::Value(FlowLength::px(20.0));
    let mut input = input();
    input.intrinsic.inline = IntrinsicSizes::new(40.0, 120.0);

    let geometry = solve_positioned_box(style, input);

    assert_eq!(geometry.logical_rect.inline_size, 170.0);
    assert_eq!(geometry.logical_rect.inline_start, 10.0);
}

#[test]
fn automatic_block_size_fills_between_definite_insets() {
    let mut style = positioned();
    style.inset.top = FlowLengthAuto::Value(FlowLength::px(10.0));
    style.inset.bottom = FlowLengthAuto::Value(FlowLength::px(20.0));

    let geometry = solve_positioned_box(style, input());

    assert_eq!(geometry.logical_rect.block_size, 70.0);
    assert_eq!(geometry.logical_rect.block_start, 10.0);
    assert!(geometry.block_size_solved);
}

#[test]
fn replaced_intrinsic_size_does_not_fill_between_definite_insets() {
    let mut style = positioned();
    style.replaced = true;
    style.inset.left = FlowLengthAuto::Value(FlowLength::px(10.0));
    style.inset.right = FlowLengthAuto::Value(FlowLength::px(20.0));
    let mut input = input();
    input.replaced = Some(ReplacedSize {
        intrinsic_size: Some(LogicalSize {
            inline: 50.0,
            block: 20.0,
        }),
    });

    let geometry = solve_positioned_box(style, input);

    assert_eq!(geometry.logical_rect.inline_size, 50.0);
    assert_eq!(geometry.logical_rect.block_size, 20.0);
    assert_eq!(geometry.logical_rect.inline_start, 10.0);
}

#[test]
fn replaced_auto_block_size_follows_its_intrinsic_ratio() {
    let mut style = positioned();
    style.replaced = true;
    style.size.width = BlockSizeValue::Length(FlowLength::px(80.0));
    let mut input = input();
    input.replaced = Some(ReplacedSize {
        intrinsic_size: Some(LogicalSize {
            inline: 50.0,
            block: 20.0,
        }),
    });

    let geometry = solve_positioned_box(style, input);

    assert_eq!(geometry.logical_rect.inline_size, 80.0);
    assert_eq!(geometry.logical_rect.block_size, 32.0);
}

#[test]
fn aspect_ratio_derives_the_block_size_from_the_shrink_to_fit_inline_size() {
    let mut style = positioned();
    style.aspect_ratio = BoxRatio::of_content(2.0);
    let mut input = input();
    input.intrinsic.inline = IntrinsicSizes::new(20.0, 60.0);

    let geometry = solve_positioned_box(style, input);

    assert_eq!(geometry.logical_rect.inline_size, 60.0);
    assert_eq!(geometry.logical_rect.block_size, 30.0);
}

#[test]
fn aspect_ratio_transfers_the_block_maximum_to_an_automatic_inline_size() {
    let mut style = positioned();
    style.aspect_ratio = BoxRatio::of_content(1.0);
    style.max_size.height = BlockSizeValue::Length(FlowLength::percent(1.0));
    let mut input = input();
    input.intrinsic.inline = IntrinsicSizes::new(20.0, 200.0);

    let geometry = solve_positioned_box(style, input);

    assert_eq!(geometry.logical_rect.inline_size, 100.0);
    assert_eq!(geometry.logical_rect.block_size, 100.0);
}

#[test]
fn a_solved_box_keeps_its_alignment_with_another_size() {
    let mut style = positioned();
    style.inset = PhysicalSides::splat(FlowLengthAuto::Value(FlowLength::px(0.0)));
    style.margin = PhysicalSides::splat(FlowLengthAuto::Auto);
    style.size.width = BlockSizeValue::Length(FlowLength::px(10.5));
    style.size.height = BlockSizeValue::Length(FlowLength::px(20.0));
    let solved = solve_positioned_box(style, input());
    assert_eq!(solved.logical_rect.inline_start, 94.75);

    let rounded = solved.with_size(LogicalSize {
        inline: 11.0,
        block: 20.0,
    });
    assert_eq!(
        rounded.logical_rect,
        LogicalRect {
            inline_start: 94.5,
            block_start: 40.0,
            inline_size: 11.0,
            block_size: 20.0,
        }
    );
    assert_eq!(rounded.with_size(solved_size(&solved)), solved);
}

fn solved_size(solved: &PositionedBoxGeometry) -> LogicalSize {
    LogicalSize {
        inline: solved.logical_rect.inline_size,
        block: solved.logical_rect.block_size,
    }
}
