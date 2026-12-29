use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::PathBuf,
};

use serde::Deserialize;

#[derive(Deserialize)]
struct Database {
    schema: u32,
    lane: String,
    engine_owner: String,
    consumer: String,
    status: String,
    sources: BTreeMap<String, Source>,
    #[serde(default)]
    legacy_names: BTreeMap<String, String>,
    shorthands: BTreeMap<String, Shorthand>,
    property: Vec<Property>,
    #[serde(default)]
    unimplemented: Vec<Unimplemented>,
    #[serde(default)]
    unimplemented_shorthand: Vec<UnimplementedShorthandEntry>,
}

#[derive(Deserialize)]
struct Source {
    url: String,
}

#[derive(Deserialize)]
struct Shorthand {
    css_name: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    longhands: Vec<String>,
    /// In place of a list: every property but these.
    all_but: Option<Vec<String>>,
    #[serde(default)]
    form: Option<String>,
    grammar: String,
    seed_values: Vec<String>,
    source: String,
}

#[derive(Deserialize)]
struct Property {
    name: String,
    value_type: String,
    inherited: bool,
    initial: String,
    grammar: String,
    seed_values: Vec<String>,
    animation: String,
    source: String,
    #[serde(default)]
    partial: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    logical_group: Option<String>,
    #[serde(default)]
    logical_axis: Option<String>,
    #[serde(default)]
    physical_axis: Option<String>,
    #[serde(default)]
    logical_side: Option<String>,
    #[serde(default)]
    physical_side: Option<String>,
    #[serde(default)]
    logical_corner: Option<String>,
    #[serde(default)]
    physical_corner: Option<String>,
}

#[derive(Deserialize)]
struct Unimplemented {
    name: String,
    group: String,
    inherited: bool,
    animation: String,
    #[serde(default)]
    logical: bool,
    #[serde(default)]
    logical_group: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
    spec: String,
}

#[derive(Deserialize)]
struct UnimplementedShorthandEntry {
    name: String,
    sub_properties: Vec<String>,
    #[serde(default)]
    aliases: Vec<String>,
    spec: String,
}

fn rust_name(css_name: &str) -> String {
    css_name
        .split('-')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .map(|ch| ch.to_ascii_uppercase())
                .into_iter()
                .chain(chars)
                .collect::<String>()
        })
        .collect()
}

fn literal(value: &str) -> String {
    format!("{value:?}")
}

fn string_slice(values: &[String]) -> String {
    let values = values
        .iter()
        .map(|value| literal(value))
        .collect::<Vec<_>>()
        .join(", ");
    format!("&[{values}]")
}

fn rust_field(css_name: &str) -> String {
    css_name.replace('-', "_")
}

fn logical_axis_variant(value: &str) -> &'static str {
    match value {
        "inline" => "crate::values::LogicalAxis::Inline",
        "block" => "crate::values::LogicalAxis::Block",
        _ => panic!("unsupported logical axis {value}"),
    }
}

fn physical_axis_variant(value: &str) -> &'static str {
    match value {
        "horizontal" => "crate::values::PhysicalAxis::Horizontal",
        "vertical" => "crate::values::PhysicalAxis::Vertical",
        _ => panic!("unsupported physical axis {value}"),
    }
}

fn logical_side_variant(value: &str) -> &'static str {
    match value {
        "block-start" => "crate::values::LogicalSide::BlockStart",
        "block-end" => "crate::values::LogicalSide::BlockEnd",
        "inline-start" => "crate::values::LogicalSide::InlineStart",
        "inline-end" => "crate::values::LogicalSide::InlineEnd",
        _ => panic!("unsupported logical side {value}"),
    }
}

fn physical_side_variant(value: &str) -> &'static str {
    match value {
        "top" => "crate::values::PhysicalSide::Top",
        "right" => "crate::values::PhysicalSide::Right",
        "bottom" => "crate::values::PhysicalSide::Bottom",
        "left" => "crate::values::PhysicalSide::Left",
        _ => panic!("unsupported physical side {value}"),
    }
}

fn shorthand_form_variant(value: &str) -> &'static str {
    match value {
        "sides" => "crate::ShorthandForm::Sides",
        "corners" => "crate::ShorthandForm::Corners",
        "line" => "crate::ShorthandForm::Line",
        "decoration" => "crate::ShorthandForm::Decoration",
        "container" => "crate::ShorthandForm::Container",
        _ => panic!("unsupported shorthand form {value}"),
    }
}

fn logical_corner_variant(value: &str) -> &'static str {
    match value {
        "start-start" => "crate::values::LogicalCorner::StartStart",
        "start-end" => "crate::values::LogicalCorner::StartEnd",
        "end-start" => "crate::values::LogicalCorner::EndStart",
        "end-end" => "crate::values::LogicalCorner::EndEnd",
        _ => panic!("unsupported logical corner {value}"),
    }
}

fn physical_corner_variant(value: &str) -> &'static str {
    match value {
        "top-left" => "crate::values::PhysicalCorner::TopLeft",
        "top-right" => "crate::values::PhysicalCorner::TopRight",
        "bottom-right" => "crate::values::PhysicalCorner::BottomRight",
        "bottom-left" => "crate::values::PhysicalCorner::BottomLeft",
        _ => panic!("unsupported physical corner {value}"),
    }
}

fn option_variant(value: Option<&String>, variant: fn(&str) -> &'static str) -> String {
    value.map_or_else(
        || "None".to_owned(),
        |value| format!("Some({})", variant(value)),
    )
}

fn value_type_path(value_type: &str) -> &'static str {
    match value_type {
        "align-content" => "crate::values::AlignContent",
        "align-items" => "crate::values::AlignItems",
        "align-self" => "crate::values::AlignSelf",
        "justify-content" => "crate::values::JustifyContent",
        "justify-items" => "crate::values::JustifyItems",
        "justify-self" => "crate::values::JustifySelf",
        "delay-list" => "crate::values::CommaList<crate::values::Delay>",
        "animation-direction-list" => "crate::values::CommaList<crate::values::AnimationDirection>",
        "animation-duration-list" => "crate::values::CommaList<crate::values::AnimationDuration>",
        "animation-fill-mode-list" => "crate::values::CommaList<crate::values::AnimationFillMode>",
        "animation-iteration-count-list" => {
            "crate::values::CommaList<crate::values::AnimationIterationCount>"
        },
        "animation-name-list" => "crate::values::CommaList<crate::values::AnimationName>",
        "animation-play-state-list" => {
            "crate::values::CommaList<crate::values::AnimationPlayState>"
        },
        "aspect-ratio" => "crate::values::AspectRatio",
        "backface-visibility" => "crate::values::BackfaceVisibility",
        "background-attachment-list" => {
            "crate::values::CommaList<crate::values::BackgroundAttachment>"
        },
        "background-box-list" => "crate::values::CommaList<crate::values::BackgroundBox>",
        "background-clip-list" => "crate::values::CommaList<crate::values::BackgroundClip>",
        "background-repeat-list" => "crate::values::CommaList<crate::values::BackgroundRepeat>",
        "background-size-list" => "crate::values::CommaList<crate::values::BackgroundSize>",
        "image-list" => "crate::values::CommaList<crate::values::Image>",
        "position-x-list" => "crate::values::CommaList<crate::values::PositionX>",
        "position-y-list" => "crate::values::CommaList<crate::values::PositionY>",
        "border-collapse" => "crate::values::BorderCollapse",
        "border-style" => "crate::values::BorderStyle",
        "border-width" => "crate::values::BorderWidth",
        "box-shadow" => "crate::values::BoxShadow",
        "text-shadow" => "crate::values::TextShadow",
        "box-sizing" => "crate::values::BoxSizing",
        "box-decoration-break" => "crate::values::BoxDecorationBreak",
        "break-after" => "crate::values::BreakAfter",
        "break-before" => "crate::values::BreakBefore",
        "break-inside" => "crate::values::BreakInside",
        "caption-side" => "crate::values::CaptionSide",
        "clip" => "crate::values::Clip",
        "clip-path" => "crate::values::ClipPath",
        "column-count" => "crate::values::ColumnCount",
        "column-span" => "crate::values::ColumnSpan",
        "column-fill" => "crate::values::ColumnFill",
        "column-width" => "crate::values::ColumnWidth",
        "table-layout" => "crate::values::TableLayout",
        "table-border-spacing" => "crate::values::TableBorderSpacing",
        "clear" => "crate::values::Clear",
        "color-scheme" => "crate::values::ColorSchemeList",
        "container-name" => "crate::values::ContainerName",
        "container-type" => "crate::values::ContainerType",
        "color" => "crate::values::ComputedColor",
        "contain" => "crate::values::Contain",
        "contain-intrinsic-length" => "crate::values::ContainIntrinsicLength",
        "content-visibility" => "crate::values::ContentVisibility",
        "direction" => "crate::values::Direction",
        "display" => "crate::values::Display",
        "baseline-source" => "crate::values::BaselineSource",
        "duration" => "crate::values::Duration",
        "duration-list" => "crate::values::CommaList<crate::values::Duration>",
        "empty-cells" => "crate::values::EmptyCells",
        "font-family" => "crate::values::FontFamily",
        "font-feature-settings" => "crate::values::FontFeatureSettings",
        "font-kerning" => "crate::values::FontKerning",
        "font-language-override" => "crate::values::FontLanguageOverride",
        "font-optical-sizing" => "crate::values::FontOpticalSizing",
        "font-size" => "crate::values::FontSize",
        "font-style" => "crate::values::FontStyle",
        "font-synthesis" => "crate::values::FontSynthesis",
        "font-synthesis-style" => "crate::values::FontSynthesisStyle",
        "font-variant-alternates" => "crate::values::FontVariantAlternates",
        "font-variant-caps" => "crate::values::FontVariantCaps",
        "font-variant-east-asian" => "crate::values::FontVariantEastAsian",
        "font-variant-ligatures" => "crate::values::FontVariantLigatures",
        "font-variant-numeric" => "crate::values::FontVariantNumeric",
        "font-variant-position" => "crate::values::FontVariantPosition",
        "font-variation-settings" => "crate::values::FontVariationSettings",
        "font-weight" => "crate::values::FontWeight",
        "font-width" => "crate::values::FontWidth",
        "flex-direction" => "crate::values::FlexDirection",
        "flex-basis" => "crate::values::FlexBasis",
        "flex-factor" => "crate::values::FlexFactor",
        "flex-wrap" => "crate::values::FlexWrap",
        "float" => "crate::values::Float",
        "gap" => "crate::values::Gap",
        "grid-auto-flow" => "crate::values::GridAutoFlow",
        "grid-auto-tracks" => "crate::values::GridAutoTracks",
        "grid-line" => "crate::values::GridLine",
        "grid-template" => "crate::values::GridTemplate",
        "grid-template-areas" => "crate::values::GridTemplateAreas",
        "hanging-punctuation" => "crate::values::HangingPunctuation",
        "inset" => "crate::values::Inset",
        "line-height" => "crate::values::LineHeight",
        "list-style-type" => "crate::values::ListStyleType",
        "content" => "crate::values::Content",
        "counter-reset" => "crate::values::CounterReset",
        "quotes" => "crate::values::Quotes",
        "counter-increment" => "crate::values::CounterIncrement",
        "counter-set" => "crate::values::CounterSet",
        "list-style-position" => "crate::values::ListStylePosition",
        "margin" => "crate::values::Margin",
        "opacity" => "crate::values::Opacity",
        "filter" => "crate::values::Filter",
        "backdrop-filter" => "crate::values::BackdropFilter",
        "auto-color" => "crate::values::AutoColor",
        "order" => "crate::values::Order",
        "orphans" => "crate::values::Orphans",
        "outline-offset" => "crate::values::OutlineOffset",
        "outline-style" => "crate::values::OutlineStyle",
        "overflow" => "crate::values::Overflow",
        "padding" => "crate::values::Padding",
        "appearance" => "crate::values::Appearance",
        "pointer-events" => "crate::values::PointerEvents",
        "touch-action" => "crate::values::TouchAction",
        "position" => "crate::values::Position",
        "radius" => "crate::values::Radius",
        "rotate" => "crate::values::Rotate",
        "scale" => "crate::values::Scale",
        "shape-outside" => "crate::values::ShapeOutside",
        "size" => "crate::values::Size",
        "spacing" => "crate::values::Spacing",
        "text-align" => "crate::values::TextAlign",
        "text-align-last" => "crate::values::TextAlignLast",
        "text-decoration-color" => "crate::values::Color",
        "text-decoration-inset" => "crate::values::TextDecorationInset",
        "text-decoration-line" => "crate::values::TextDecorationLine",
        "text-decoration-skip-ink" => "crate::values::TextDecorationSkipInk",
        "text-decoration-style" => "crate::values::TextDecorationStyle",
        "text-decoration-thickness" => "crate::values::TextDecorationThickness",
        "text-indent" => "crate::values::TextIndent",
        "text-justify" => "crate::values::TextJustify",
        "text-overflow" => "crate::values::TextOverflow",
        "text-transform" => "crate::values::TextTransform",
        "text-underline-offset" => "crate::values::TextUnderlineOffset",
        "text-underline-position" => "crate::values::TextUnderlinePosition",
        "text-wrap-mode" => "crate::values::TextWrapMode",
        "overflow-wrap" => "crate::values::OverflowWrap",
        "word-break" => "crate::values::WordBreak",
        "line-break" => "crate::values::LineBreak",
        "hyphens" => "crate::values::Hyphens",
        "tab-size" => "crate::values::TabSize",
        "perspective" => "crate::values::Perspective",
        "edge-position" => "crate::values::EdgePosition",
        "transform" => "crate::values::Transform",
        "transform-box" => "crate::values::TransformBox",
        "transform-origin" => "crate::values::TransformOrigin",
        "transform-style" => "crate::values::TransformStyle",
        "translate" => "crate::values::Translate",
        "timing-function-list" => "crate::values::CommaList<crate::values::TimingFunction>",
        "transition-behavior-list" => "crate::values::CommaList<crate::values::TransitionBehavior>",
        "transition-property" => "crate::values::TransitionProperty",
        "visibility" => "crate::values::Visibility",
        "widows" => "crate::values::Widows",
        "vertical-align" => "crate::values::VerticalAlign",
        "white-space-collapse" => "crate::values::WhiteSpaceCollapse",
        "writing-mode" => "crate::values::WritingMode",
        "text-orientation" => "crate::values::TextOrientation",
        "text-combine-upright" => "crate::values::TextCombineUpright",
        "z-index" => "crate::values::ZIndex",
        _ => panic!("unsupported value_type {value_type}"),
    }
}

fn value_type_is_copy(value_type: &str) -> bool {
    !matches!(
        value_type,
        "animation-name"
            | "background-attachment-list"
            | "background-box-list"
            | "background-clip-list"
            | "background-repeat-list"
            | "background-size-list"
            | "image-list"
            | "position-x-list"
            | "position-y-list"
            | "box-shadow"
            | "text-shadow"
            | "text-overflow"
            | "color-scheme"
            | "clip-path"
            | "color"
            | "container-name"
            | "font-family"
            | "font-feature-settings"
            | "font-language-override"
            | "font-variation-settings"
            | "grid-auto-tracks"
            | "grid-line"
            | "grid-template"
            | "grid-template-areas"
            | "list-style-type"
            | "auto-color"
            | "content"
            | "counter-reset"
            | "quotes"
            | "counter-increment"
            | "counter-set"
            | "transform"
            | "filter"
            | "delay-list"
            | "duration-list"
            | "animation-direction-list"
            | "animation-duration-list"
            | "animation-fill-mode-list"
            | "animation-iteration-count-list"
            | "animation-name-list"
            | "animation-play-state-list"
            | "timing-function-list"
            | "transition-behavior-list"
            | "transition-property"
    )
}

fn initial_expression(property: &Property) -> &'static str {
    match (property.value_type.as_str(), property.initial.as_str()) {
        ("align-content", "normal") => {
            "crate::values::AlignContent(crate::values::ContentAlignment::NORMAL)"
        },
        ("align-items", "normal") => {
            "crate::values::AlignItems(crate::values::SelfAlignment::NORMAL)"
        },
        ("align-self", "auto") => "crate::values::AlignSelf(crate::values::SelfAlignment::AUTO)",
        ("justify-content", "normal") => {
            "crate::values::JustifyContent(crate::values::ContentAlignment::NORMAL)"
        },
        ("justify-items", "legacy") => "crate::values::JustifyItems::LEGACY",
        ("justify-self", "auto") => {
            "crate::values::JustifySelf(crate::values::SelfAlignment::AUTO)"
        },
        ("delay-list", "0s") => "crate::values::CommaList::one(crate::values::Delay::ZERO)",
        ("animation-direction-list", "normal") => {
            "crate::values::CommaList::one(crate::values::AnimationDirection::Normal)"
        },
        ("animation-duration-list", "auto") => {
            "crate::values::CommaList::one(crate::values::AnimationDuration::Auto)"
        },
        ("animation-fill-mode-list", "none") => {
            "crate::values::CommaList::one(crate::values::AnimationFillMode::None)"
        },
        ("animation-iteration-count-list", "1") => {
            "crate::values::CommaList::one(crate::values::AnimationIterationCount::ONE)"
        },
        ("animation-name-list", "none") => {
            "crate::values::CommaList::one(crate::values::AnimationName::None)"
        },
        ("animation-play-state-list", "running") => {
            "crate::values::CommaList::one(crate::values::AnimationPlayState::Running)"
        },
        ("aspect-ratio", "auto") => "crate::values::AspectRatio::Auto",
        ("backface-visibility", "visible") => "crate::values::BackfaceVisibility::Visible",
        ("background-attachment-list", "scroll") => {
            "crate::values::CommaList::one(crate::values::BackgroundAttachment::Scroll)"
        },
        ("background-box-list", "padding-box") => {
            "crate::values::CommaList::one(crate::values::BackgroundBox::PaddingBox)"
        },
        ("background-clip-list", "border-box") => {
            "crate::values::CommaList::one(crate::values::BackgroundClip::BORDER_BOX)"
        },
        ("background-repeat-list", "repeat") => {
            "crate::values::CommaList::one(crate::values::BackgroundRepeat::REPEAT)"
        },
        ("background-size-list", "auto") => {
            "crate::values::CommaList::one(crate::values::BackgroundSize::AUTO)"
        },
        ("image-list", "none") => "crate::values::CommaList::one(crate::values::Image::None)",
        ("position-x-list", "0%") => {
            "crate::values::CommaList::one(crate::values::PositionX::START)"
        },
        ("position-y-list", "0%") => {
            "crate::values::CommaList::one(crate::values::PositionY::START)"
        },
        ("border-collapse", "separate") => "crate::values::BorderCollapse::Separate",
        ("border-style", "none") => "crate::values::BorderStyle::None",
        ("border-width", "medium") => "crate::values::BorderWidth::Medium",
        ("box-shadow" | "text-shadow", "none") => "crate::values::Shadows::NONE",
        ("box-sizing", "content-box") => "crate::values::BoxSizing::ContentBox",
        ("box-decoration-break", "slice") => "crate::values::BoxDecorationBreak::Slice",
        ("break-after", "auto") => "crate::values::BreakAfter::Auto",
        ("break-before", "auto") => "crate::values::BreakBefore::Auto",
        ("break-inside", "auto") => "crate::values::BreakInside::Auto",
        ("caption-side", "top") => "crate::values::CaptionSide::Top",
        ("clip", "auto") => "crate::values::Clip::Auto",
        ("clip-path", "none") => "crate::values::ClipPath::None",
        ("column-count", "auto") => "crate::values::ColumnCount::Auto",
        ("column-span", "none") => "crate::values::ColumnSpan::None",
        ("column-fill", "balance") => "crate::values::ColumnFill::Balance",
        ("column-width", "auto") => "crate::values::ColumnWidth::Auto",
        ("table-layout", "auto") => "crate::values::TableLayout::Auto",
        ("table-border-spacing", "0") => "crate::values::TableBorderSpacing::ZERO",
        ("clear", "none") => "crate::values::Clear::None",
        ("color-scheme", "normal") => "crate::values::ColorSchemeList::NORMAL",
        ("container-name", "none") => "crate::values::ContainerName::None",
        ("container-type", "normal") => "crate::values::ContainerType::Normal",
        ("color", "transparent") => "crate::values::ComputedColor::TRANSPARENT",
        ("color", "currentcolor") => "crate::values::ComputedColor::CURRENT_COLOR",
        ("color", "CanvasText") => "crate::values::ComputedColor::CANVAS_TEXT",
        ("contain", "none") => "crate::values::Contain::NONE",
        ("contain-intrinsic-length", "none") => "crate::values::ContainIntrinsicLength::None",
        ("content-visibility", "visible") => "crate::values::ContentVisibility::Visible",
        ("direction", "ltr") => "crate::values::Direction::Ltr",
        ("display", "inline") => "crate::values::Display::INLINE",
        ("baseline-source", "auto") => "crate::values::BaselineSource::Auto",
        ("duration", "0s") => "crate::values::Duration::ZERO",
        ("duration-list", "0s") => "crate::values::CommaList::one(crate::values::Duration::ZERO)",
        ("empty-cells", "show") => "crate::values::EmptyCells::Show",
        ("font-family", "depends-on-user-agent") => "crate::values::FontFamily::UserAgentDefault",
        ("font-feature-settings", "normal") => "crate::values::FontFeatureSettings::Normal",
        ("font-kerning", "auto") => "crate::values::FontKerning::Auto",
        ("font-language-override", "normal") => "crate::values::FontLanguageOverride::Normal",
        ("font-optical-sizing", "auto") => "crate::values::FontOpticalSizing::Auto",
        ("font-size", "medium") => "crate::values::FontSize::Medium",
        ("font-style", "normal") => "crate::values::FontStyle::Normal",
        ("font-synthesis", "auto") => "crate::values::FontSynthesis::Auto",
        ("font-synthesis-style", "auto") => "crate::values::FontSynthesisStyle::Auto",
        ("font-variant-alternates", "normal") => "crate::values::FontVariantAlternates::Normal",
        ("font-variant-caps", "normal") => "crate::values::FontVariantCaps::Normal",
        ("font-variant-east-asian", "normal") => "crate::values::FontVariantEastAsian::NORMAL",
        ("font-variant-ligatures", "normal") => "crate::values::FontVariantLigatures::NORMAL",
        ("font-variant-numeric", "normal") => "crate::values::FontVariantNumeric::NORMAL",
        ("font-variant-position", "normal") => "crate::values::FontVariantPosition::Normal",
        ("font-variation-settings", "normal") => "crate::values::FontVariationSettings::Normal",
        ("font-weight", "normal") => "crate::values::FontWeight::Normal",
        ("font-width", "normal") => "crate::values::FontWidth::NORMAL",
        ("flex-direction", "row") => "crate::values::FlexDirection::Row",
        ("flex-basis", "auto") => "crate::values::FlexBasis::Width(crate::values::Size::Auto)",
        ("flex-factor", "0") => "crate::values::FlexFactor::ZERO",
        ("flex-factor", "1") => "crate::values::FlexFactor::ONE",
        ("flex-wrap", "nowrap") => "crate::values::FlexWrap::NoWrap",
        ("float", "none") => "crate::values::Float::None",
        ("gap", "0") => "crate::values::Gap::ZERO",
        ("gap", "normal") => "crate::values::Gap::Normal",
        ("grid-auto-flow", "row") => "crate::values::GridAutoFlow::Row",
        ("grid-auto-tracks", "auto") => "crate::values::GridAutoTracks::auto()",
        ("grid-line", "auto") => "crate::values::GridLine::Auto",
        ("grid-template", "none") => "crate::values::GridTemplate::None",
        ("grid-template-areas", "none") => "crate::values::GridTemplateAreas::None",
        ("hanging-punctuation", "none") => "crate::values::HangingPunctuation::NONE",
        ("inset", "auto") => "crate::values::Inset::Auto",
        ("line-height", "normal") => "crate::values::LineHeight::Normal",
        ("list-style-type", "disc") => "crate::values::ListStyleType::DISC",
        ("content", "normal") => "crate::values::Content::Normal",
        ("quotes", "auto") => "crate::values::Quotes::Auto",
        ("counter-reset", "none") => "crate::values::CounterReset(Vec::new())",
        ("counter-increment", "none") => "crate::values::CounterIncrement(Vec::new())",
        ("counter-set", "none") => "crate::values::CounterSet(Vec::new())",
        ("list-style-position", "outside") => "crate::values::ListStylePosition::Outside",
        ("margin", "0") => "crate::values::Margin::Value(crate::values::LengthPercentage::ZERO)",
        ("opacity", "1") => "crate::values::Opacity::ONE",
        ("filter", "none") => "crate::values::Filter::None",
        ("backdrop-filter", "none") => "crate::values::BackdropFilter::None",
        ("order", "0") => "crate::values::Order::ZERO",
        ("orphans", "2") => "crate::values::Orphans(2)",
        ("auto-color", "auto") => "crate::values::AutoColor::Auto",
        ("outline-offset", "0") => "crate::values::OutlineOffset::ZERO",
        ("outline-style", "none") => "crate::values::OutlineStyle::None",
        ("overflow", "visible") => "crate::values::Overflow::Visible",
        ("padding", "0") => "crate::values::Padding::ZERO",
        ("appearance", "none") => "crate::values::Appearance::None",
        ("pointer-events", "auto") => "crate::values::PointerEvents::Auto",
        ("touch-action", "auto") => "crate::values::TouchAction::AUTO",
        ("position", "static") => "crate::values::Position::Static",
        ("radius", "0") => "crate::values::Radius::ZERO",
        ("rotate", "none") => "crate::values::Rotate::None",
        ("scale", "none") => "crate::values::Scale::None",
        ("shape-outside", "none") => "crate::values::ShapeOutside::None",
        ("size", "auto") => "crate::values::Size::Auto",
        ("size", "none") => "crate::values::Size::None",
        ("spacing", "normal") => "crate::values::Spacing::Normal",
        ("text-align", "start") => "crate::values::TextAlign::Start",
        ("text-align-last", "auto") => "crate::values::TextAlignLast::Auto",
        ("text-decoration-color", "currentcolor") => "crate::values::ComputedColor::CURRENT_COLOR",
        ("text-decoration-inset", "0") => "crate::values::TextDecorationInset::ZERO",
        ("text-decoration-line", "none") => "crate::values::TextDecorationLine::NONE",
        ("text-decoration-skip-ink", "auto") => "crate::values::TextDecorationSkipInk::Auto",
        ("text-decoration-style", "solid") => "crate::values::TextDecorationStyle::Solid",
        ("text-decoration-thickness", "auto") => "crate::values::TextDecorationThickness::Auto",
        ("text-indent", "0") => "crate::values::TextIndent::ZERO",
        ("text-justify", "auto") => "crate::values::TextJustify::Auto",
        ("text-overflow", "clip") => "crate::values::TextOverflow::CLIP",
        ("text-transform", "none") => "crate::values::TextTransform::NONE",
        ("text-underline-offset", "auto") => "crate::values::TextUnderlineOffset::Auto",
        ("text-underline-position", "auto") => "crate::values::TextUnderlinePosition::AUTO",
        ("text-wrap-mode", "wrap") => "crate::values::TextWrapMode::Wrap",
        ("overflow-wrap", "normal") => "crate::values::OverflowWrap::Normal",
        ("word-break", "normal") => "crate::values::WordBreak::Normal",
        ("line-break", "auto") => "crate::values::LineBreak::Auto",
        ("hyphens", "manual") => "crate::values::Hyphens::Manual",
        ("tab-size", "8") => "crate::values::TabSize::DEFAULT",
        ("perspective", "none") => "crate::values::Perspective::None",
        ("edge-position", "50% 50%") => "crate::values::EdgePosition::CENTER",
        ("transform", "none") => "crate::values::Transform::None",
        ("transform-box", "view-box") => "crate::values::TransformBox::ViewBox",
        ("transform-origin", "50% 50%") => "crate::values::TransformOrigin::CENTER",
        ("transform-style", "flat") => "crate::values::TransformStyle::Flat",
        ("translate", "none") => "crate::values::Translate::None",
        ("timing-function-list", "ease") => {
            "crate::values::CommaList::one(crate::values::TimingFunction::Ease)"
        },
        ("transition-behavior-list", "normal") => {
            "crate::values::CommaList::one(crate::values::TransitionBehavior::Normal)"
        },
        ("transition-property", "all") => "crate::values::TransitionProperty::ALL",
        ("visibility", "visible") => "crate::values::Visibility::Visible",
        ("widows", "2") => "crate::values::Widows(2)",
        ("vertical-align", "baseline") => "crate::values::VerticalAlign::Baseline",
        ("white-space-collapse", "collapse") => "crate::values::WhiteSpaceCollapse::Collapse",
        ("writing-mode", "horizontal-tb") => "crate::values::WritingMode::HorizontalTb",
        ("text-orientation", "mixed") => "crate::values::TextOrientation::Mixed",
        ("text-combine-upright", "none") => "crate::values::TextCombineUpright::None",
        ("z-index", "auto") => "crate::values::ZIndex::Auto",
        _ => panic!(
            "unsupported initial value {} for {} ({})",
            property.initial, property.name, property.value_type
        ),
    }
}

fn validate(db: &Database) {
    assert_eq!(db.schema, 1, "unsupported properties.toml schema");
    assert!(
        db.property.len() >= 87,
        "the native Cambium lane must retain at least the 87-property receipt"
    );

    let mut names = BTreeSet::new();
    for property in &db.property {
        assert!(
            names.insert(property.name.as_str()),
            "duplicate property {}",
            property.name
        );
        assert!(
            !property.initial.is_empty(),
            "{} has no initial value",
            property.name
        );
        value_type_path(&property.value_type);
        initial_expression(property);
        assert!(
            !property.grammar.is_empty(),
            "{} has no grammar",
            property.name
        );
        assert!(
            !property.seed_values.is_empty(),
            "{} has no seed values",
            property.name
        );
        assert!(
            matches!(
                property.animation.as_str(),
                "by-computed-value" | "discrete" | "none"
            ),
            "{} has unsupported animation class {}",
            property.name,
            property.animation
        );
        assert!(
            db.sources.contains_key(&property.source),
            "{} cites missing source {}",
            property.name,
            property.source
        );
        let logical_mappings = usize::from(property.logical_axis.is_some())
            + usize::from(property.logical_side.is_some())
            + usize::from(property.logical_corner.is_some());
        let physical_mappings = usize::from(property.physical_axis.is_some())
            + usize::from(property.physical_side.is_some())
            + usize::from(property.physical_corner.is_some());
        assert!(
            logical_mappings <= 1,
            "{} has multiple logical mappings",
            property.name
        );
        assert!(
            physical_mappings <= 1,
            "{} has multiple physical mappings",
            property.name
        );
        assert!(
            logical_mappings == 0 || physical_mappings == 0,
            "{} is both a logical and physical mapping",
            property.name
        );
        assert_eq!(
            property.logical_group.is_some(),
            logical_mappings + physical_mappings > 0,
            "{} must pair logical_group with exactly one mapping",
            property.name
        );
        if let Some(value) = property.logical_axis.as_deref() {
            logical_axis_variant(value);
        }
        if let Some(value) = property.physical_axis.as_deref() {
            physical_axis_variant(value);
        }
        if let Some(value) = property.logical_side.as_deref() {
            logical_side_variant(value);
        }
        if let Some(value) = property.physical_side.as_deref() {
            physical_side_variant(value);
        }
        if let Some(value) = property.logical_corner.as_deref() {
            logical_corner_variant(value);
        }
        if let Some(value) = property.physical_corner.as_deref() {
            physical_corner_variant(value);
        }
    }

    for property in &db.property {
        let Some(group) = property.logical_group.as_deref() else {
            continue;
        };
        if property.logical_axis.is_some() {
            for target in ["horizontal", "vertical"] {
                assert!(
                    db.property.iter().any(|candidate| {
                        candidate.logical_group.as_deref() == Some(group)
                            && candidate.physical_axis.as_deref() == Some(target)
                    }),
                    "{} logical group {group} has no {target} target",
                    property.name
                );
            }
        }
        if property.logical_side.is_some() {
            for target in ["top", "right", "bottom", "left"] {
                assert!(
                    db.property.iter().any(|candidate| {
                        candidate.logical_group.as_deref() == Some(group)
                            && candidate.physical_side.as_deref() == Some(target)
                    }),
                    "{} logical group {group} has no {target} target",
                    property.name
                );
            }
        }
        if property.logical_corner.is_some() {
            for target in ["top-left", "top-right", "bottom-right", "bottom-left"] {
                assert!(
                    db.property.iter().any(|candidate| {
                        candidate.logical_group.as_deref() == Some(group)
                            && candidate.physical_corner.as_deref() == Some(target)
                    }),
                    "{} logical group {group} has no {target} target",
                    property.name
                );
            }
        }
    }

    for (key, shorthand) in &db.shorthands {
        let css_name = shorthand
            .css_name
            .clone()
            .unwrap_or_else(|| key.replace('_', "-"));
        assert!(
            !shorthand.longhands.is_empty(),
            "{css_name} has no longhands"
        );
        assert!(!shorthand.grammar.is_empty(), "{css_name} has no grammar");
        assert!(
            !shorthand.seed_values.is_empty(),
            "{css_name} has no seed values"
        );
        assert!(
            db.sources.contains_key(&shorthand.source),
            "{css_name} cites missing source {}",
            shorthand.source
        );
        for longhand in &shorthand.longhands {
            assert!(
                names.contains(longhand.as_str()),
                "{css_name} expands to missing longhand {longhand}"
            );
        }
        if let Some(form) = shorthand.form.as_deref() {
            shorthand_form_variant(form);
            let types: Vec<&str> = shorthand
                .longhands
                .iter()
                .filter_map(|name| db.property.iter().find(|property| property.name == *name))
                .map(|property| property.value_type.as_str())
                .collect();
            let fits = match form {
                "sides" => {
                    matches!(types.len(), 2 | 4) && types.iter().all(|held| *held == types[0])
                },
                "corners" => types == ["radius"; 4],
                "container" => types == ["container-name", "container-type"],
                "decoration" => {
                    types
                        == [
                            "text-decoration-line",
                            "text-decoration-thickness",
                            "text-decoration-style",
                            "color",
                        ]
                },
                _ => {
                    types.len().is_multiple_of(3)
                        && types.iter().enumerate().all(|(place, held)| {
                            let line = ["border-width", "border-style", "color"];
                            *held == line[place * 3 / types.len()]
                        })
                },
            };
            assert!(
                fits,
                "the longhands of {css_name} do not have the form {form}"
            );
        }
    }

    let shorthand_names: BTreeSet<String> = db.shorthands.iter().map(shorthand_name).collect();
    let mut known = BTreeSet::new();
    for entry in &db.unimplemented {
        assert!(
            !names.contains(entry.name.as_str()) && !shorthand_names.contains(&entry.name),
            "{} is implemented; remove its [[unimplemented]] entry",
            entry.name
        );
        assert!(
            known.insert(entry.name.clone()),
            "duplicate unimplemented entry {}",
            entry.name
        );
        assert!(!entry.group.is_empty(), "{} has no group", entry.name);
        assert!(!entry.spec.is_empty(), "{} has no spec", entry.name);
        assert!(
            matches!(
                entry.animation.as_str(),
                "by-computed-value" | "discrete" | "none"
            ),
            "{} has unsupported animation class {}",
            entry.name,
            entry.animation
        );
    }
    for entry in &db.unimplemented_shorthand {
        assert!(
            !names.contains(entry.name.as_str()) && !shorthand_names.contains(&entry.name),
            "{} is implemented; remove its [[unimplemented_shorthand]] entry",
            entry.name
        );
        assert!(
            known.insert(entry.name.clone()),
            "duplicate unimplemented entry {}",
            entry.name
        );
        assert!(
            !entry.sub_properties.is_empty(),
            "{} has no sub_properties",
            entry.name
        );
        assert!(!entry.spec.is_empty(), "{} has no spec", entry.name);
    }
    let named = every_name(db);
    let mut taken: BTreeSet<&str> = named.iter().map(|(name, _)| name.as_str()).collect();
    for (name, aliases) in &named {
        for alias in other_names(db, name, aliases) {
            assert!(
                taken.insert(alias),
                "alias {alias} of {name} is in the catalog already"
            );
        }
    }
    for (legacy, stands_for) in &db.legacy_names {
        assert!(
            named.iter().any(|(name, _)| name == stands_for),
            "{legacy} stands for {stands_for}, which is not in the catalog"
        );
    }
}

fn list_all_longhands(db: &mut Database) {
    let missing = db.unimplemented.iter().map(|entry| entry.name.as_str());
    let known = db.property.iter().map(|property| property.name.as_str());
    let known: BTreeSet<&str> = known.chain(missing).collect();
    for (key, shorthand) in &mut db.shorthands {
        let Some(left_out) = &shorthand.all_but else {
            continue;
        };
        assert!(
            shorthand.longhands.is_empty(),
            "{key} has both longhands and all_but"
        );
        for name in left_out {
            assert!(
                known.contains(name.as_str()),
                "{key} leaves out missing property {name}"
            );
        }
        let names = db.property.iter().map(|property| &property.name);
        shorthand.longhands = names
            .filter(|name| !left_out.contains(name))
            .cloned()
            .collect();
    }
}

fn shorthand_name((key, shorthand): (&String, &Shorthand)) -> String {
    let name = shorthand.css_name.clone();
    name.unwrap_or_else(|| key.replace('_', "-"))
}

fn other_names<'a>(db: &'a Database, name: &str, aliases: &'a [String]) -> Vec<&'a str> {
    let legacy = db
        .legacy_names
        .iter()
        .filter(|(_, stands_for)| *stands_for == name);
    let aliases = aliases.iter().map(String::as_str);
    aliases
        .chain(legacy.map(|(alias, _)| alias.as_str()))
        .collect()
}

fn every_name(db: &Database) -> Vec<(String, &[String])> {
    let longhands = db
        .property
        .iter()
        .map(|entry| (entry.name.clone(), &entry.aliases[..]));
    let shorthands = db.shorthands.iter();
    let shorthands = shorthands.map(|entry| (shorthand_name(entry), &entry.1.aliases[..]));
    let missing = db.unimplemented.iter();
    let missing = missing.map(|entry| (entry.name.clone(), &entry.aliases[..]));
    let missing_shorthands = db.unimplemented_shorthand.iter();
    let missing_shorthands =
        missing_shorthands.map(|entry| (entry.name.clone(), &entry.aliases[..]));
    let known = longhands.chain(shorthands);
    known.chain(missing).chain(missing_shorthands).collect()
}

fn generate(db: &Database) -> String {
    let mut out = String::new();

    out.push_str(&format!(
        "pub const DATABASE_SCHEMA: u32 = {};\n",
        db.schema
    ));
    out.push_str(&format!("pub const LANE: &str = {};\n", literal(&db.lane)));
    out.push_str(&format!(
        "pub const ENGINE_OWNER: &str = {};\n",
        literal(&db.engine_owner)
    ));
    out.push_str(&format!(
        "pub const CONSUMER: &str = {};\n",
        literal(&db.consumer)
    ));
    out.push_str(&format!(
        "pub const CATALOG_STATUS: &str = {};\n\n",
        literal(&db.status)
    ));

    out.push_str(
        "#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]\n\
         pub enum AnimationClass {\n    ByComputedValue,\n    Discrete,\n    None,\n}\n\n",
    );
    let value_types = db
        .property
        .iter()
        .map(|property| property.value_type.as_str())
        .collect::<BTreeSet<_>>();
    out.push_str(
        "#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]\n\
         pub enum ValueType {\n",
    );
    for value_type in &value_types {
        out.push_str(&format!("    {},\n", rust_name(value_type)));
    }
    out.push_str("}\n\n");
    out.push_str(
        "#[derive(Clone, Copy, Debug, Eq, PartialEq)]\n\
         pub struct PropertyMetadata {\n\
         \x20   pub id: PropertyId,\n\
         \x20   pub name: &'static str,\n\
         \x20   pub value_type: ValueType,\n\
         \x20   pub inherited: bool,\n\
         \x20   pub initial: &'static str,\n\
         \x20   pub partial: Option<&'static str>,\n\
         \x20   pub grammar: &'static str,\n\
         \x20   pub seed_values: &'static [&'static str],\n\
         \x20   pub animation: AnimationClass,\n\
         \x20   pub logical_group: Option<&'static str>,\n\
         \x20   pub logical_axis: Option<crate::values::LogicalAxis>,\n\
         \x20   pub physical_axis: Option<crate::values::PhysicalAxis>,\n\
         \x20   pub logical_side: Option<crate::values::LogicalSide>,\n\
         \x20   pub physical_side: Option<crate::values::PhysicalSide>,\n\
         \x20   pub logical_corner: Option<crate::values::LogicalCorner>,\n\
         \x20   pub physical_corner: Option<crate::values::PhysicalCorner>,\n\
         \x20   pub source_url: &'static str,\n\
         }\n\n",
    );
    out.push_str(
        "#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]\n\
         #[repr(u8)]\n\
         pub enum PropertyId {\n",
    );
    for property in &db.property {
        out.push_str(&format!("    {},\n", rust_name(&property.name)));
    }
    out.push_str(
        "}\n\nimpl PropertyId {\n\
         \x20   pub const fn resolves_relative_lengths(self) -> bool {\n\
         \x20       use crate::values::ResolveViewport;\n\
         \x20       match self {\n",
    );
    for property in &db.property {
        out.push_str(&format!(
            "            Self::{} => <{} as ResolveViewport>::RESOLVES_RELATIVE,\n",
            rust_name(&property.name),
            value_type_path(&property.value_type)
        ));
    }
    out.push_str("        }\n    }\n\n    pub const ALL: &'static [Self] = &[\n");
    for property in &db.property {
        out.push_str(&format!("        Self::{},\n", rust_name(&property.name)));
    }
    out.push_str(
        "    ];\n\n    pub fn from_css_name(name: &str) -> Option<Self> {\n        match name {\n",
    );
    for property in &db.property {
        out.push_str(&format!(
            "            {} => Some(Self::{}),\n",
            literal(&property.name),
            rust_name(&property.name)
        ));
        for alias in other_names(db, &property.name, &property.aliases) {
            out.push_str(&format!(
                "            {} => Some(Self::{}),\n",
                literal(alias),
                rust_name(&property.name)
            ));
        }
    }
    out.push_str("            _ => None,\n        }\n    }\n\n    pub const fn metadata(self) -> PropertyMetadata {\n        match self {\n");
    for property in &db.property {
        let animation = match property.animation.as_str() {
            "by-computed-value" => "AnimationClass::ByComputedValue",
            "discrete" => "AnimationClass::Discrete",
            "none" => "AnimationClass::None",
            _ => unreachable!("validated animation class"),
        };
        let source = &db.sources[&property.source].url;
        out.push_str(&format!(
            "            Self::{variant} => PropertyMetadata {{ id: Self::{variant}, name: {name}, value_type: ValueType::{value_type}, inherited: {inherited}, initial: {initial}, partial: {partial}, grammar: {grammar}, seed_values: {seed_values}, animation: {animation}, logical_group: {logical_group}, logical_axis: {logical_axis}, physical_axis: {physical_axis}, logical_side: {logical_side}, physical_side: {physical_side}, logical_corner: {logical_corner}, physical_corner: {physical_corner}, source_url: {source} }},\n",
            variant = rust_name(&property.name),
            name = literal(&property.name),
            value_type = rust_name(&property.value_type),
            inherited = property.inherited,
            initial = literal(&property.initial),
            partial = match &property.partial {
                Some(note) => format!("Some({})", literal(note)),
                None => "None".to_owned(),
            },
            grammar = literal(&property.grammar),
            seed_values = string_slice(&property.seed_values),
            logical_group = property
                .logical_group
                .as_deref()
                .map_or_else(|| "None".to_owned(), |group| format!("Some({})", literal(group))),
            logical_axis = option_variant(property.logical_axis.as_ref(), logical_axis_variant),
            physical_axis = option_variant(property.physical_axis.as_ref(), physical_axis_variant),
            logical_side = option_variant(property.logical_side.as_ref(), logical_side_variant),
            physical_side = option_variant(property.physical_side.as_ref(), physical_side_variant),
            logical_corner =
                option_variant(property.logical_corner.as_ref(), logical_corner_variant),
            physical_corner =
                option_variant(property.physical_corner.as_ref(), physical_corner_variant),
            source = literal(source),
        ));
    }
    out.push_str(
        "        }\n    }\n\n\
         \x20   pub fn to_physical(\n\
         \x20       self,\n\
         \x20       writing_mode: crate::values::WritingMode,\n\
         \x20       direction: crate::values::Direction,\n\
         \x20   ) -> Self {\n\
         \x20       match self {\n",
    );
    for property in &db.property {
        let (reads, variant, targets): (_, fn(&str) -> &'static str, &[&str]) =
            if let Some(axis) = &property.logical_axis {
                let reads = format!("{}.to_physical(writing_mode)", logical_axis_variant(axis));
                (reads, physical_axis_variant, &["horizontal", "vertical"])
            } else if let Some(side) = &property.logical_side {
                let side = logical_side_variant(side);
                let reads = format!("{side}.to_physical(writing_mode, direction)");
                (
                    reads,
                    physical_side_variant,
                    &["top", "right", "bottom", "left"],
                )
            } else if let Some(corner) = &property.logical_corner {
                let corner = logical_corner_variant(corner);
                let reads = format!("{corner}.to_physical(writing_mode, direction)");
                let targets = &["top-left", "top-right", "bottom-right", "bottom-left"];
                (reads, physical_corner_variant, targets)
            } else {
                continue;
            };
        out.push_str(&format!(
            "            Self::{} => match {reads} {{\n",
            rust_name(&property.name)
        ));
        for target in targets {
            let physical = db
                .property
                .iter()
                .find(|candidate| {
                    candidate.logical_group == property.logical_group
                        && [
                            &candidate.physical_axis,
                            &candidate.physical_side,
                            &candidate.physical_corner,
                        ]
                        .into_iter()
                        .any(|held| held.as_deref() == Some(*target))
                })
                .expect("validated logical target");
            out.push_str(&format!(
                "                {} => Self::{},\n",
                variant(target),
                rust_name(&physical.name)
            ));
        }
        out.push_str("            },\n");
    }
    out.push_str(
        "            _ => self,\n        }\n    }\n\n\
         \x20   pub const fn is_logical(self) -> bool {\n\
         \x20       let metadata = self.metadata();\n\
         \x20       metadata.logical_axis.is_some()\n\
         \x20           || metadata.logical_side.is_some()\n\
         \x20           || metadata.logical_corner.is_some()\n\
         \x20   }\n\
         }\n\n",
    );

    out.push_str("#[derive(Clone, Debug, PartialEq)]\npub enum PropertyValue {\n");
    for value_type in &value_types {
        out.push_str(&format!(
            "    {}({}),\n",
            rust_name(value_type),
            value_type_path(value_type)
        ));
    }
    out.push_str("}\n\nimpl PropertyValue {\n    pub fn parse(property: PropertyId, input: &str) -> Result<Self, crate::values::ParseError> {\n        match property {\n");
    for property in &db.property {
        let check = match (property.value_type.as_str(), property.initial.as_str()) {
            ("size", "none") => ".and_then(crate::values::Size::as_limit)",
            ("size", _) => ".and_then(crate::values::Size::as_size)",
            _ => "",
        };
        out.push_str(&format!(
            "            PropertyId::{property} => input.parse::<{value_path}>(){check}.map(Self::{value_variant}),\n",
            property = rust_name(&property.name),
            value_path = value_type_path(&property.value_type),
            value_variant = rust_name(&property.value_type),
        ));
    }
    out.push_str("        }\n    }\n\n    pub const fn value_type(&self) -> ValueType {\n        match self {\n");
    for value_type in &value_types {
        let variant = rust_name(value_type);
        out.push_str(&format!(
            "            Self::{variant}(..) => ValueType::{variant},\n"
        ));
    }
    out.push_str(
        "        }\n    }\n\n    pub fn to_css_string(&self) -> String {\n        match self {\n",
    );
    for value_type in &value_types {
        out.push_str(&format!(
            "            Self::{}(value) => value.to_string(),\n",
            rust_name(value_type)
        ));
    }
    out.push_str(
        "        }\n    }\n\n    pub fn resolve_viewport(&self, viewport_width: f32, viewport_height: f32) -> Self {\n        match self {\n",
    );
    for value_type in &value_types {
        let variant = rust_name(value_type);
        out.push_str(&format!(
            "            Self::{variant}(value) => Self::{variant}(crate::values::ResolveViewport::resolve_viewport(value, viewport_width, viewport_height)),\n"
        ));
    }
    out.push_str(
        "        }\n    }\n\n    pub fn resolve_relative_lengths(&self, environment: crate::values::RelativeLengthEnvironment) -> Self {\n        match self {\n",
    );
    for value_type in &value_types {
        let variant = rust_name(value_type);
        out.push_str(&format!(
            "            Self::{variant}(value) => Self::{variant}(crate::values::ResolveViewport::resolve_relative_lengths(value, environment)),\n"
        ));
    }
    out.push_str("        }\n    }\n}\n\n");

    out.push_str("#[derive(Clone, Debug, PartialEq)]\npub struct ComputedValues {\n");
    for property in &db.property {
        out.push_str(&format!(
            "    pub {}: {},\n",
            rust_field(&property.name),
            value_type_path(&property.value_type)
        ));
    }
    out.push_str(
        "}\n\nimpl Default for ComputedValues {\n    fn default() -> Self {\n        Self {\n",
    );
    for property in &db.property {
        out.push_str(&format!(
            "            {}: {},\n",
            rust_field(&property.name),
            initial_expression(property)
        ));
    }
    out.push_str("        }\n    }\n}\n\nimpl ComputedValues {\n    pub fn initial() -> &'static Self {\n        static INITIAL: std::sync::LazyLock<ComputedValues> =\n            std::sync::LazyLock::new(ComputedValues::default);\n        &INITIAL\n    }\n\n    pub fn for_child(parent: &Self) -> Self {\n        let initial = Self::initial();\n        Self {\n");
    for property in &db.property {
        let field = rust_field(&property.name);
        let source = if property.inherited {
            "parent"
        } else {
            "initial"
        };
        let read = if value_type_is_copy(&property.value_type) {
            ""
        } else {
            ".clone()"
        };
        out.push_str(&format!("            {field}: {source}.{field}{read},\n"));
    }
    out.push_str("        }\n    }\n\n    pub fn set(&mut self, property: PropertyId, value: PropertyValue) -> Result<(), PropertyValue> {\n        match (property, value) {\n");
    for property in &db.property {
        let property_variant = rust_name(&property.name);
        let value_variant = rust_name(&property.value_type);
        let field = rust_field(&property.name);
        out.push_str(&format!(
            "            (PropertyId::{property_variant}, PropertyValue::{value_variant}(value)) => {{ self.{field} = value; Ok(()) }},\n"
        ));
    }
    out.push_str("            (_, value) => Err(value),\n        }\n    }\n\n    pub fn copy_property_from(&mut self, property: PropertyId, source: &Self) {\n        match property {\n");
    for property in &db.property {
        let property_variant = rust_name(&property.name);
        let field = rust_field(&property.name);
        if value_type_is_copy(&property.value_type) {
            out.push_str(&format!(
                "            PropertyId::{property_variant} => self.{field} = source.{field},\n"
            ));
        } else {
            out.push_str(&format!(
                "            PropertyId::{property_variant} => self.{field} = source.{field}.clone(),\n"
            ));
        }
    }
    out.push_str("        }\n    }\n\n");

    out.push_str(
        "\x20   pub fn resolve_relative_lengths_in_place(\n\
         \x20       &mut self,\n\
         \x20       environment: crate::values::RelativeLengthEnvironment,\n\
         \x20   ) -> bool {\n\
         \x20       use crate::values::ResolveViewport;\n\
         \x20       let mut changed = false;\n",
    );
    for property in &db.property {
        let field = rust_field(&property.name);
        let path = value_type_path(&property.value_type);
        out.push_str(&format!(
            "        if <{path} as ResolveViewport>::RESOLVES_RELATIVE {{\n\
             \x20           let next = ResolveViewport::resolve_relative_lengths(&self.{field}, environment);\n\
             \x20           if next != self.{field} {{\n\
             \x20               self.{field} = next;\n\
             \x20               changed = true;\n\
             \x20           }}\n\
             \x20       }}\n"
        ));
    }
    out.push_str("        changed\n    }\n\n");

    out.push_str(
        "\x20   pub fn resolve_used_colors_in_place(\n\
         \x20       &mut self,\n\
         \x20       context: crate::values::UsedColorContext,\n\
         \x20   ) {\n",
    );
    for property in &db.property {
        let field = rust_field(&property.name);
        match property.value_type.as_str() {
            "color" => out.push_str(&format!(
                "        self.{field} = crate::values::ComputedColor::Absolute(self.{field}.resolve_used(context));\n"
            )),
            "auto-color" => {
                let used = match property.name.as_str() {
                    "outline-color" => "used_outline(self.outline_style, &self.accent_color, context)",
                    _ => "used_accent(context)",
                };
                out.push_str(&format!(
                    "        self.{field} = crate::values::AutoColor::Color(crate::values::ComputedColor::Absolute(self.{field}.{used}));\n"
                ));
            },
            "image-list" | "box-shadow" | "text-shadow" => out.push_str(&format!(
                "        self.{field}.change_colors(&mut |color| *color = crate::values::ComputedColor::Absolute(color.resolve_used(context)));\n"
            )),
            _ => {},
        }
    }
    out.push_str(
        "    }\n\n\
         \x20   pub(crate) fn resolve_system_colors_in_place(\n\
         \x20       &mut self,\n\
         \x20       context: crate::values::UsedColorContext,\n\
         \x20   ) {\n",
    );
    for property in &db.property {
        let field = rust_field(&property.name);
        match property.value_type.as_str() {
            "color" if property.name != "color" => out.push_str(&format!(
                "        self.{field}.resolve_system_colors(context);\n"
            )),
            "auto-color" => out.push_str(&format!(
                "        if let crate::values::AutoColor::Color(color) = &mut self.{field} {{\n\
                 \x20           color.resolve_system_colors(context);\n\
                 \x20       }}\n"
            )),
            "image-list" | "box-shadow" | "text-shadow" => out.push_str(&format!(
                "        self.{field}.change_colors(&mut |color| color.resolve_system_colors(context));\n"
            )),
            _ => {},
        }
    }
    out.push_str("    }\n}\n\n");

    out.push_str(
        "#[derive(Clone, Copy, Debug, Eq, PartialEq)]\n\
         pub struct ShorthandMetadata {\n\
         \x20   pub id: ShorthandId,\n\
         \x20   pub name: &'static str,\n\
         \x20   pub longhands: &'static [PropertyId],\n\
         \x20   pub form: Option<crate::ShorthandForm>,\n\
         \x20   pub grammar: &'static str,\n\
         \x20   pub seed_values: &'static [&'static str],\n\
         \x20   pub source_url: &'static str,\n\
         }\n\n",
    );
    out.push_str(
        "#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]\n\
         pub enum ShorthandId {\n",
    );
    for entry in &db.shorthands {
        let name = shorthand_name(entry);
        out.push_str(&format!("    {},\n", rust_name(&name)));
    }
    out.push_str("}\n\nimpl ShorthandId {\n    pub const ALL: &'static [Self] = &[\n");
    for entry in &db.shorthands {
        let name = shorthand_name(entry);
        out.push_str(&format!("        Self::{},\n", rust_name(&name)));
    }
    out.push_str(
        "    ];\n\n    pub fn from_css_name(name: &str) -> Option<Self> {\n        match name {\n",
    );
    for entry in &db.shorthands {
        let name = shorthand_name(entry);
        for name_or_alias in
            [name.as_str()]
                .into_iter()
                .chain(other_names(db, &name, &entry.1.aliases))
        {
            out.push_str(&format!(
                "            {} => Some(Self::{}),\n",
                literal(name_or_alias),
                rust_name(&name)
            ));
        }
    }
    out.push_str("            _ => None,\n        }\n    }\n\n    pub const fn metadata(self) -> ShorthandMetadata {\n        match self {\n");
    for entry in &db.shorthands {
        let (name, shorthand) = (shorthand_name(entry), entry.1);
        let longhands = shorthand
            .longhands
            .iter()
            .map(|name| format!("PropertyId::{}", rust_name(name)))
            .collect::<Vec<_>>()
            .join(", ");
        let source = &db.sources[&shorthand.source].url;
        out.push_str(&format!(
            "            Self::{variant} => ShorthandMetadata {{ id: Self::{variant}, name: {name}, longhands: &[{longhands}], form: {form}, grammar: {grammar}, seed_values: {seed_values}, source_url: {source} }},\n",
            variant = rust_name(&name),
            form = option_variant(shorthand.form.as_ref(), shorthand_form_variant),
            name = literal(&name),
            grammar = literal(&shorthand.grammar),
            seed_values = string_slice(&shorthand.seed_values),
            source = literal(source),
        ));
    }
    out.push_str("        }\n    }\n}\n\n");

    out.push_str(
        "impl PropertyValue {\n\
         \x20   pub fn interpolate(&self, other: &Self, progress: f64) -> Self {\n\
         \x20       match (self, other) {\n",
    );
    for value_type in &value_types {
        let variant = rust_name(value_type);
        out.push_str(&format!(
            "            (Self::{variant}(a), Self::{variant}(b)) => Self::{variant}(crate::values::Interpolate::interpolate(a, b, progress)),\n"
        ));
    }
    out.push_str(
        "            _ => {\n\
         \x20               if progress < 0.5 {\n\
         \x20                   self.clone()\n\
         \x20               } else {\n\
         \x20                   other.clone()\n\
         \x20               }\n\
         \x20           },\n\
         \x20       }\n\
         \x20   }\n\n\
         \x20   pub fn interpolates_with(&self, other: &Self) -> bool {\n\
         \x20       match (self, other) {\n",
    );
    for value_type in &value_types {
        let variant = rust_name(value_type);
        out.push_str(&format!(
            "            (Self::{variant}(a), Self::{variant}(b)) => crate::values::Interpolate::between(a, b, 0.5).is_some(),\n"
        ));
    }
    out.push_str(
        "            _ => false,\n\
         \x20       }\n\
         \x20   }\n\
         }\n\n",
    );
    out.push_str(
        "impl ComputedValues {\n\
         \x20   pub fn get(&self, property: PropertyId) -> PropertyValue {\n\
         \x20       match property {\n",
    );
    for property in &db.property {
        let read = if value_type_is_copy(&property.value_type) {
            ""
        } else {
            ".clone()"
        };
        out.push_str(&format!(
            "            PropertyId::{variant} => PropertyValue::{value_variant}(self.{field}{read}),\n",
            variant = rust_name(&property.name),
            value_variant = rust_name(&property.value_type),
            field = rust_field(&property.name),
        ));
    }
    out.push_str(
        "        }\n    }\n\n    pub fn has_same(&self, other: &Self, property: PropertyId) -> bool {\n        match property {\n",
    );
    for property in &db.property {
        out.push_str(&format!(
            "            PropertyId::{variant} => self.{field} == other.{field},\n",
            variant = rust_name(&property.name),
            field = rust_field(&property.name),
        ));
    }
    out.push_str("        }\n    }\n}\n\n");

    out.push_str(
        "#[derive(Clone, Copy, Debug, Eq, PartialEq)]\n\
         pub enum UnimplementedAnimation {\n\
         \x20   ByComputedValue,\n\
         \x20   Discrete,\n\
         \x20   NotAnimatable,\n\
         }\n\n\
         #[derive(Clone, Copy, Debug, Eq, PartialEq)]\n\
         pub struct UnimplementedLonghand {\n\
         \x20   pub name: &'static str,\n\
         \x20   pub group: &'static str,\n\
         \x20   pub inherited: bool,\n\
         \x20   pub animation: UnimplementedAnimation,\n\
         \x20   pub logical: bool,\n\
         \x20   pub logical_group: Option<&'static str>,\n\
         \x20   pub spec_url: &'static str,\n\
         }\n\n\
         #[derive(Clone, Copy, Debug, Eq, PartialEq)]\n\
         pub struct UnimplementedShorthand {\n\
         \x20   pub name: &'static str,\n\
         \x20   pub sub_properties: &'static [&'static str],\n\
         \x20   pub spec_url: &'static str,\n\
         }\n\n",
    );
    out.push_str("pub const UNIMPLEMENTED_LONGHANDS: &[UnimplementedLonghand] = &[\n");
    for entry in &db.unimplemented {
        let animation = match entry.animation.as_str() {
            "by-computed-value" => "UnimplementedAnimation::ByComputedValue",
            "discrete" => "UnimplementedAnimation::Discrete",
            "none" => "UnimplementedAnimation::NotAnimatable",
            _ => unreachable!("validated animation class"),
        };
        out.push_str(&format!(
            "    UnimplementedLonghand {{ name: {name}, group: {group}, inherited: {inherited}, animation: {animation}, logical: {logical}, logical_group: {logical_group}, spec_url: {spec} }},\n",
            name = literal(&entry.name),
            group = literal(&entry.group),
            inherited = entry.inherited,
            logical = entry.logical,
            logical_group = entry.logical_group.as_deref().map_or_else(
                || "None".to_owned(),
                |group| format!("Some({})", literal(group)),
            ),
            spec = literal(&entry.spec),
        ));
    }
    out.push_str("];\n\n");
    out.push_str("pub const UNIMPLEMENTED_SHORTHANDS: &[UnimplementedShorthand] = &[\n");
    for entry in &db.unimplemented_shorthand {
        out.push_str(&format!(
            "    UnimplementedShorthand {{ name: {name}, sub_properties: {subs}, spec_url: {spec} }},\n",
            name = literal(&entry.name),
            subs = string_slice(&entry.sub_properties),
            spec = literal(&entry.spec),
        ));
    }
    out.push_str("];\n\n");
    out.push_str("pub const PROPERTY_ALIASES: &[(&str, &str)] = &[\n");
    for (name, aliases) in every_name(db) {
        for alias in other_names(db, &name, aliases) {
            out.push_str(&format!("    ({}, {}),\n", literal(alias), literal(&name)));
        }
    }
    out.push_str("];\n\n");
    out.push_str(
        "pub fn unimplemented_longhand(name: &str) -> Option<&'static UnimplementedLonghand> {\n\
         \x20   let index = match name {\n",
    );
    for (index, entry) in db.unimplemented.iter().enumerate() {
        out.push_str(&format!(
            "        {} => {index}usize,\n",
            literal(&entry.name)
        ));
        for alias in other_names(db, &entry.name, &entry.aliases) {
            out.push_str(&format!("        {} => {index}usize,\n", literal(alias)));
        }
    }
    out.push_str(
        "        _ => return None,\n    };\n    Some(&UNIMPLEMENTED_LONGHANDS[index])\n}\n\n",
    );
    out.push_str(
        "pub fn unimplemented_shorthand(name: &str) -> Option<&'static UnimplementedShorthand> {\n\
         \x20   let index = match name {\n",
    );
    for (index, entry) in db.unimplemented_shorthand.iter().enumerate() {
        out.push_str(&format!(
            "        {} => {index}usize,\n",
            literal(&entry.name)
        ));
        for alias in other_names(db, &entry.name, &entry.aliases) {
            out.push_str(&format!("        {} => {index}usize,\n", literal(alias)));
        }
    }
    out.push_str(
        "        _ => return None,\n    };\n    Some(&UNIMPLEMENTED_SHORTHANDS[index])\n}\n",
    );
    out
}

fn main() {
    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let database_path = manifest_dir.join("properties.toml");
    println!("cargo:rerun-if-changed={}", database_path.display());

    let source = fs::read_to_string(&database_path).expect("read properties.toml");
    let mut database: Database = toml::from_str(&source).expect("parse properties.toml");
    list_all_longhands(&mut database);
    validate(&database);

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out_dir.join("properties.rs"), generate(&database))
        .expect("write generated properties.rs");
}
