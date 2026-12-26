#![forbid(unsafe_code)]

mod alignment;
mod id_hash;
mod block;
mod box_tree;
mod flow;
mod fragment_tree;
mod fragmentation;
mod grid;
mod grid_geometry;
mod multicol;
mod intrinsic;
mod positioning;
mod sticky;
mod table;
mod taffy_adapter;

pub use alignment::{
    ContentAlignment, ContentPosition, OverflowAlignment, SelfAlignment, SelfPosition,
};
pub use id_hash::{IdMap, IdSet};
pub use block::{
    BlockBoxSizing, BlockContainingBlock, BlockCornerRadii, BlockCornerRadius, BlockDeferral,
    BlockDimensions, BlockFormattingContext, BlockMarginCollapse, BlockMarginState, BlockPlacement,
    BlockPosition, BlockSizeValue, BlockStyle, ClearSide, CollapsedMargin, FloatAvailableSpace,
    FloatAvoidingPlacement, FloatLineConstraints, FloatReferenceBox, FloatSide, FlowLength,
    FlowLengthAuto, OverconstrainedInlineAlignment, UsedInlineSize, solve_float_inline_size,
    solve_in_flow_inline_size, solve_in_flow_inline_size_for_available,
    solve_shrink_to_fit_inline_size,
};
pub use box_tree::{
    AnonymousBoxKind, BoxGeneration, BoxId, BoxOrigin, BoxTreeInput, ChildSpliceRefusal,
    ContainingBlock, ContainingBlockEstablishment, CssBox, CssBoxTree, DisplayInside,
    DisplayOutside, DisplayRole, FloatContextProvenance, FormattingContextKind, InternalTableRole,
    PositioningScheme, PseudoElement, generate_box_tree,
};
pub use flow::{
    Direction, FlowAxes, LogicalAxis, LogicalOffset, LogicalRect, LogicalSides, LogicalSize,
    PhysicalOffset, PhysicalRect, PhysicalSide, PhysicalSides, PhysicalSize, WritingMode,
};
pub use grid::{
    Available, CalcSlot, ContainerFrame, GridAreas, GridAutoFlow, GridAxis, GridChild,
    GridContainerInput, GridItemInput, GridLayout, GridLength, GridName, GridOutcome,
    GridPlacement, GridRequest, GridTemplate, ItemBox, ItemMeasure, ItemOutput, LinePair,
    MAX_GRID_TRACKS, MaxTrackBreadth, MinTrackBreadth, NamedArea, PerAxis, PlacedItem,
    PositionedArea, RepeatCount, Repetition, SizeQuery, TemplateEntry, TrackSize, layout_grid,
};
pub use grid_geometry::{GridAxisGeometry, GridGeometry};
pub use fragment_tree::{
    Baselines, Fragment, FragmentId, FragmentTree, LayoutIdentityMap, LayoutResult, StaticPosition,
    StaticPositionSource,
};
#[cfg(feature = "experimental-fragmentation-kernel")]
pub use fragmentation::{BlockBreakToken, ClearanceState, FloatExclusionState, InlineResumeState};
pub use fragmentation::{
    BreakToken, DeferredBreakKind, DeferredBreakToken, Fragmentainer, FragmentainerId,
    FragmentainerKind, FragmentationContext, FragmentationContextId, MulticolFill,
    SequentialMulticolInput,
};
pub use intrinsic::{
    IntrinsicQueryError, IntrinsicQueryState, IntrinsicSizeCache, IntrinsicSizeKind,
    IntrinsicSizeQuery, IntrinsicSizes, block_intrinsic_sizes_for_definite_inline,
};
pub use multicol::{
    TableSlice,
    BlockColumnInput, BlockColumnLayout, ColumnBreakAvoidance, ColumnLineMeasure, ColumnSection, ColumnTracks,
    LineColumn, LineColumns,
};
pub use positioning::{
    PositionedBoxGeometry, PositionedBoxInput, ReplacedSize, solve_positioned_box,
};
pub use sticky::{StickyAxisInput, solve_sticky_axis};
pub use table::{
    CellCollapsedBorderMetrics, CollapsedBorderGeometry, CollapsedBorderGeometryError,
    CollapsedBorderInteropDeferral, CollapsedBorderMetricError, CollapsedBorderMetrics,
    CollapsedBorderPaintSegment, CollapsedBorderProjection, CollapsedBorderSegmentMetric,
    CollapsedBorderSideMetrics, CollapsedTracks, GridEdgeOrientation, ResolvedTableBorder, ResolvedTableBorderGrid,
    TableAxisStyle, TableBlockLayout, TableBorderCandidate, TableBorderCandidates,
    TableBorderDisposition, TableBorderError, TableBorderLedgerEntry, TableBorderOrderKey,
    TableBorderOrigin, TableBorderPrecedence, TableBorderResolutionError, TableBorderSide,
    TableBorderSides, TableBorderSource, TableBorderSources, TableBorderStyle, TableCell,
    TableCellAlignment, TableCellInput, TableCellOutput, TableCellPlacement, TableCellRequest,
    TableCellStyle, TableColumns, TableFragment, TableFragmentRole, TableFragments, TableGrid,
    TableGridEdge, TableGridError, TableGridInputs, TableGridLines, TableRowSpan, TableSlot,
    TableStyles, TableTrack, TableTrackGroup, TableTrackGroupKind, TableTrackInput,
    TableTrackSpan, TableTracks, collect_table_border_candidates, compare_table_border_candidates,
    layout_table_block, project_collapsed_border_metrics, resolve_collapsed_border_geometry,
    resolve_table_border_candidates, size_table_columns,
};
pub use taffy_adapter::{
    AlgorithmAvailableSpace, AlgorithmCore, AlgorithmKind, AlgorithmLayout, AlgorithmNodeId,
    AlgorithmSize, AlgorithmTree, BlockAlgorithm, FragmentationDispatch,
    FragmentationOutput, NodeReplay, NodeRounding,
};
