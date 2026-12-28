#![forbid(unsafe_code)]

mod animations;
pub mod authoring;
mod box_tree;
mod document;
mod dom;
mod generated_image;
mod image_decode;
mod image_resources;
mod intersection;
mod invalidation;
mod layout;
mod legacy_color;
mod paint;
pub mod phase;
mod placement;
mod point_places;
mod presentational_hints;
mod principal_flow;
#[cfg(any(feature = "scripted-dom", test))]
#[doc(hidden)]
pub mod scripted_instance;
mod scroll_geometry;
mod shown_children;
mod style;
pub mod table_block;
mod table_borders;
pub mod table_shadow;
mod table_wrapper;
mod text;
mod text_fragment;
mod transform_context;
mod transitions;
mod translated_geometry;

pub(crate) const TABLE_LAYOUT: bool = !cfg!(feature = "without-table-layout");

#[inline(always)]
pub(crate) fn with_recursion_stack<R>(descend: impl FnOnce() -> R) -> R {
    const RED_ZONE: usize = 512 * 1024;
    const GROWTH: usize = 2 * 1024 * 1024;
    stacker::maybe_grow(RED_ZONE, GROWTH, descend)
}

pub use buckram::{
    AnonymousBoxKind, Baselines, BoxGeneration, BoxId, BoxOrigin, BreakToken, ContainingBlock,
    ContainingBlockEstablishment, CssBox, CssBoxTree, DisplayInside, DisplayOutside, DisplayRole,
    FormattingContextKind, Fragment, FragmentId, FragmentTree, FragmentationContextId,
    InternalTableRole, LayoutResult, LogicalRect, PhysicalRect, PositioningScheme, PseudoElement,
};
pub use document::{
    ClickOutcome, LayoutDamage, LayoutDamageKind, LinkTarget, LiveryDocument,
    rendered_generated_text, rendered_visible,
};
pub use dom::{ElementRef, InteractionStates, SelectorTree};
pub use image_resources::{DocumentImageSources, ImagePixels, ImageSourceLookup, VectorImage};
pub use intersection::{Intersection, IntersectionFrame, MarginValue, Margins, ZERO_MARGINS};
pub use invalidation::{AttributeSnapshot, ElementSnapshot, IncrementalStyle, RestyleStats};
pub use layout::{
    BorrowedLayoutRoute, BorrowedLayoutWork, BoxSpliceRefusal, FragmentEdges,
    LayoutError, LiveryLayout, ScrollBatchDelta, content_box_size, estimated_used_value_context,
    fragment_edges, hit_test, hit_test_all_with_scroll, hit_test_with_scroll, layout,
    layout_with_text_system, resolve_container_query_styles,
    resolve_container_query_styles_with_text_system, used_value_context_with_text_system,
    UsedValueContext,
};
pub use livery::media::{ColorScheme, Device, NormalScheme, ViewportSize, ViewportSizes};
pub use livery::selector::{PseudoClass, StatePseudoClass};
pub use livery::stylesheet::{
    CssomRule, CssomRuleKind, FontFaceRule, RuleEdit, RuleMutationError,
};
pub use livery::values::Overflow;
pub use livery::{
    InlineShorthandComponent, InlineShorthandExpansion, PropertyId,
    canonicalize_specified_longhand, canonicalize_specified_value, classify_specified_shorthand,
    is_implemented_shorthand, reconstruct_specified_shorthand, specified_shorthand_longhands,
    specified_shorthands, supports_condition, supports_declaration,
};
pub use paint::{
    FrameSlot, LiveryPaintList, NestedScrollSlot, RetainedPaintWork, RetainedTextPaint, RetainedTextPaintEdit, TextPaintPhase, TransformGap, TransformGapKind, emit_paint_list,
    emit_paint_list_with_text_system, emit_paint_list_with_text_system_scrolled_with_images,
    emit_paint_list_with_text_system_scrolled_with_images_and_document_base,
    emit_paint_list_with_text_system_scrolled_with_images_and_external_textures,
    emit_paint_list_with_text_system_scrolled_with_images_and_external_textures_with_document_base,
};
pub use placement::{ElementGeometry, element_geometry};
pub use point_places::{PointPlaces, point_places};
pub use presentational_hints::{
    LegacyDescendantAlignment, PresentationalDeclarations, PresentationalHintDiagnostic,
    PresentationalHintProvider, PresentationalHints,
};
pub use scroll_geometry::{
    Carrier, PageView, Reveal, ScrollMetrics, ancestor_scroll, bring_into_view, carrier, carriers,
    inline_boxes, is_scroll_container, page_extent, reveal, scroll_metrics, scroll_step,
};
pub use livery::values::Color;
pub use style::{
    ActiveFontFaces, PageColors, PageDefaults,
    DraftRefusal, explain_element_cascade, prepare_stylesheet_draft, write_inline_stylesheet,
    AuthorStylesheet, StylePlane, StyleSet, WantedImport,
    resolve_styles, resolve_styles_with_presentational_hints,
};
pub use text::{
    FontLedger, GenericFontError, TextCluster, TextRange, TextRect, TextSelection,
    TextShapingOptions, TextShapingStats, TextSystem, rendered_text,
};
pub use text_fragment::{
    NavigationFragment, TextDirective, parse_fragment_directive, parse_text_directive,
};
pub use layout_dom_api::{ScrollPlace, fragment_target};
pub use translated_geometry::{TranslatedGeometry, walk_translated_geometry};

/// How a web page looks before its own rules, from the rendering section of the HTML Standard.
pub const PAGE_UA_DEFAULTS: &str = include_str!("page_sheet.css");

pub const CAMBIUM_UA_DEFAULTS: &str = r#"
html, body, main, section, article, header, footer, nav, aside,
div, blockquote, h1, h2, h3, h4, h5, h6, p, ul, ol, menu, pre {
    display: block;
}
li { display: list-item; }
:focus-visible { outline: auto; }
hr {
    display: block;
    color: gray;
    border-style: inset;
    border-width: 1px;
    margin: 0.5em auto;
    overflow: hidden;
}

table { display: table; box-sizing: border-box; border-collapse: separate; border-spacing: 2px; }
thead { display: table-header-group; vertical-align: middle; }
tbody { display: table-row-group; vertical-align: middle; }
tfoot { display: table-footer-group; vertical-align: middle; }
colgroup { display: table-column-group; }
col { display: table-column; }
tr { display: table-row; }
td, th { display: table-cell; padding: 1px; vertical-align: inherit; }
caption { display: table-caption; }

thead, tbody, tfoot, tr {
    border-top-color: inherit;
    border-right-color: inherit;
    border-bottom-color: inherit;
    border-left-color: inherit;
}

table[rules=none i], table[rules=groups i], table[rules=rows i],
table[rules=cols i], table[rules=all i], table[frame=void i],
table[frame=above i], table[frame=below i], table[frame=hsides i],
table[frame=lhs i], table[frame=rhs i], table[frame=vsides i],
table[frame=box i], table[frame=border i],
table[rules=none i] > tr > td, table[rules=none i] > tr > th,
table[rules=groups i] > tr > td, table[rules=groups i] > tr > th,
table[rules=rows i] > tr > td, table[rules=rows i] > tr > th,
table[rules=cols i] > tr > td, table[rules=cols i] > tr > th,
table[rules=all i] > tr > td, table[rules=all i] > tr > th,
table[rules=none i] > thead > tr > td, table[rules=none i] > thead > tr > th,
table[rules=groups i] > thead > tr > td, table[rules=groups i] > thead > tr > th,
table[rules=rows i] > thead > tr > td, table[rules=rows i] > thead > tr > th,
table[rules=cols i] > thead > tr > td, table[rules=cols i] > thead > tr > th,
table[rules=all i] > thead > tr > td, table[rules=all i] > thead > tr > th,
table[rules=none i] > tbody > tr > td, table[rules=none i] > tbody > tr > th,
table[rules=groups i] > tbody > tr > td, table[rules=groups i] > tbody > tr > th,
table[rules=rows i] > tbody > tr > td, table[rules=rows i] > tbody > tr > th,
table[rules=cols i] > tbody > tr > td, table[rules=cols i] > tbody > tr > th,
table[rules=all i] > tbody > tr > td, table[rules=all i] > tbody > tr > th,
table[rules=none i] > tfoot > tr > td, table[rules=none i] > tfoot > tr > th,
table[rules=groups i] > tfoot > tr > td, table[rules=groups i] > tfoot > tr > th,
table[rules=rows i] > tfoot > tr > td, table[rules=rows i] > tfoot > tr > th,
table[rules=cols i] > tfoot > tr > td, table[rules=cols i] > tfoot > tr > th,
table[rules=all i] > tfoot > tr > td, table[rules=all i] > tfoot > tr > th {
    border-top-color: black;
    border-right-color: black;
    border-bottom-color: black;
    border-left-color: black;
}

button, input, select, textarea {
    display: inline-block;
}

input[type=hidden i] {
    display: none;
}

input[type=checkbox i], input[type=radio i] {
    width: 13px;
    height: 13px;
}

button, input[type=button i], input[type=submit i], input[type=reset i] {
    padding: 1px 6px;
    box-sizing: border-box;
}

img {
    display: inline-block;
}

iframe {
    border-top-width: 2px;
    border-right-width: 2px;
    border-bottom-width: 2px;
    border-left-width: 2px;
    border-top-style: inset;
    border-right-style: inset;
    border-bottom-style: inset;
    border-left-style: inset;
}

head, title, meta, link, style, script, template {
    display: none;
}

[hidden]:not([hidden=until-found i]):not(embed) {
    display: none;
}

slot {
    display: contents;
}

body { margin: 8px; }
h1 { font-size: 2em; margin: 0.67em 0; font-weight: bold; }
h2 { font-size: 1.5em; margin: 0.83em 0; font-weight: bold; }
h3 { font-size: 1.17em; margin: 1em 0; font-weight: bold; }
p, ul, ol, menu, pre { margin-block-start: 1em; margin-block-end: 1em; }
blockquote { margin: 1em 40px; }
ul, ol, menu { padding-left: 40px; counter-reset: list-item; }
ul, menu { list-style-type: disc; }
ul ul, ul menu, ol ul, ol menu, menu ul, menu menu { list-style-type: circle; }
ul ul ul, ul ul menu, ul ol ul, ul ol menu, ul menu ul, ul menu menu,
ol ul ul, ol ul menu, ol ol ul, ol ol menu, ol menu ul, ol menu menu,
menu ul ul, menu ul menu, menu ol ul, menu ol menu, menu menu ul, menu menu menu {
    list-style-type: square;
}
ol { list-style-type: decimal; }
pre { white-space: pre; }
"#;
