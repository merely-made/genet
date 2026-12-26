use std::{cell::Cell, sync::LazyLock};

use livery::{
    ComputedValues, PropertyId,
    media::ViewportSizes,
    values::{
        BorderStyle, BorderWidth, ColumnWidth, FontFeatureSettings, FontLength, FontLengths,
        FontSize, FontVariationSettings, Length, LengthPercentage, LengthUnit, LineHeight,
        MissingLengths, RelativeLengthEnvironment,
    },
};

use crate::{TextSystem, layout::border_width_px, paint::used_font_size};

static INITIAL: LazyLock<ComputedValues> = LazyLock::new(ComputedValues::default);

#[derive(Clone, Copy)]
pub(super) enum Root<'a> {
    Itself,
    Other(Option<&'a ComputedValues>),
}

impl<'a> Root<'a> {
    fn outside(self) -> &'a ComputedValues {
        match self {
            Self::Itself | Self::Other(None) => &INITIAL,
            Self::Other(Some(style)) => style,
        }
    }

    fn font(self) -> Font<'a> {
        match self {
            Self::Itself => Font::OWN,
            Self::Other(_) => Font::of(self.outside()),
        }
    }
}

#[derive(Clone, Copy)]
struct Font<'a> {
    face: Option<&'a ComputedValues>,
    lines: Option<&'a ComputedValues>,
}

impl<'a> Font<'a> {
    const OWN: Self = Self {
        face: None,
        lines: None,
    };

    const fn of(style: &'a ComputedValues) -> Self {
        Self {
            face: Some(style),
            lines: Some(style),
        }
    }

    const fn with_lines_of(style: &'a ComputedValues) -> Self {
        Self {
            face: None,
            lines: Some(style),
        }
    }

    fn known(self, own: &ComputedValues) -> FontLengths {
        let lengths = FontLengths::of_size(used_font_size(self.face.unwrap_or(own)));
        match fixed_line_height(self.lines.unwrap_or(own)) {
            Some(height) => lengths.with(FontLength::LineHeight, height),
            None => lengths,
        }
    }

    fn measure(
        self,
        mut known: FontLengths,
        wanted: impl Iterator<Item = FontLength>,
        own: &ComputedValues,
        text: &mut TextSystem,
    ) -> FontLengths {
        for length in wanted {
            let style = match length {
                FontLength::LineHeight => self.lines,
                _ => self.face,
            };
            known = known.with(length, text.font_length(style.unwrap_or(own), length));
        }
        known
    }
}

fn fixed_line_height(style: &ComputedValues) -> Option<f32> {
    match style.line_height {
        LineHeight::Number(_) => style.line_height.used_px(used_font_size(style)),
        LineHeight::Value(value) => absolute_px(value),
        LineHeight::Normal => None,
    }
}

fn absolute_px(value: LengthPercentage) -> Option<f32> {
    match value {
        LengthPercentage::Zero => Some(0.0),
        LengthPercentage::Length(Length {
            value,
            unit: LengthUnit::Px,
        }) => Some(value),
        _ => None,
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Unknown {
    Assume,
    Keep,
}

struct Passes<'a> {
    environment: RelativeLengthEnvironment<'a>,
    text: Option<&'a mut TextSystem>,
    missing: MissingLengths,
}

impl Passes<'_> {
    fn run(
        &mut self,
        own: &mut ComputedValues,
        font: Font<'_>,
        root_font: Font<'_>,
        unknown: Unknown,
        resolve: impl Fn(&mut ComputedValues, RelativeLengthEnvironment<'_>),
    ) {
        let noted = Cell::new(MissingLengths::default());
        let (mut known, mut known_of_root) = (font.known(own), root_font.known(own));
        let first: RelativeLengthEnvironment<'_> = self.environment;
        resolve(
            own,
            first
                .with_font(known)
                .with_root_font(known_of_root)
                .noting(&noted),
        );
        let missing = noted.get();
        self.missing = self.missing.union(missing);
        let measurable = missing.fonts() && self.text.is_some();
        if !missing.any() || unknown == Unknown::Keep && !measurable {
            return;
        }
        if let Some(text) = self.text.as_deref_mut() {
            known = font.measure(known, missing.font(), own, text);
            known_of_root = root_font.measure(known_of_root, missing.root_font(), own, text);
        }
        let second = match unknown {
            Unknown::Keep => self
                .environment
                .with_font(known)
                .with_root_font(known_of_root),
            Unknown::Assume => self
                .environment
                .with_font(known.assumed())
                .with_root_font(known_of_root.assumed())
                .with_container_fallback(),
        };
        resolve(own, second);
    }
}

pub(super) fn compute(
    computed: &mut ComputedValues,
    parent: Option<&ComputedValues>,
    root: Root<'_>,
    environment: RelativeLengthEnvironment<'_>,
    text: Option<&mut TextSystem>,
) -> MissingLengths {
    let parent = parent.unwrap_or(&INITIAL);
    let mut passes = Passes {
        environment,
        text,
        missing: MissingLengths::default(),
    };
    compute_font_traits(computed, parent);
    compute_font_size(computed, parent, root, &mut passes);
    compute_line_height(computed, parent, root, &mut passes);
    passes.run(computed, Font::OWN, root.font(), Unknown::Keep, resolve);
    if let ColumnWidth::Length(length) = computed.column_width {
        computed.column_width = ColumnWidth::Length(match absolute_px(length) {
            Some(px) => LengthPercentage::Length(Length::px(px.max(0.0))),
            None => length,
        });
    }
    computed.flex_basis = computed.flex_basis.computed_value();
    passes.missing
}

pub(super) fn resolve(computed: &mut ComputedValues, environment: RelativeLengthEnvironment<'_>) {
    computed.resolve_relative_lengths_in_place(environment);
    let known = match computed.outline_width {
        BorderWidth::Length(length) => length.unit == LengthUnit::Px,
        BorderWidth::Calc(_) => false,
        BorderWidth::Thin | BorderWidth::Medium | BorderWidth::Thick => true,
    };
    if known {
        let width = border_width_px(BorderStyle::Solid, computed.outline_width, 0.0);
        computed.outline_width = BorderWidth::Length(Length::px(whole_line_width(width)));
    }
}

pub(crate) fn whole_line_width(width: f32) -> f32 {
    if width > 0.0 {
        width.floor().max(1.0)
    } else {
        0.0
    }
}

fn compute_font_traits(computed: &mut ComputedValues, parent: &ComputedValues) {
    computed.font_weight = computed
        .font_weight
        .computed(parent.font_weight.value(400.0));
    computed.font_width = computed.font_width.computed();
    computed.font_style = computed.font_style.computed();
    computed.font_feature_settings = std::mem::replace(
        &mut computed.font_feature_settings,
        FontFeatureSettings::Normal,
    )
    .computed();
    computed.font_variation_settings = std::mem::replace(
        &mut computed.font_variation_settings,
        FontVariationSettings::Normal,
    )
    .computed();
}

fn compute_font_size(
    computed: &mut ComputedValues,
    parent: &ComputedValues,
    root: Root<'_>,
    passes: &mut Passes<'_>,
) {
    if let FontSize::Value(value) = computed.font_size
        && absolute_px(value).is_none()
    {
        passes.run(
            computed,
            Font::of(parent),
            Font::of(root.outside()),
            Unknown::Assume,
            |own, environment| {
                if let FontSize::Value(value) = own.font_size {
                    own.font_size = FontSize::Value(value.resolve_relative(environment));
                }
            },
        );
    }
    computed.font_size = FontSize::px(
        computed
            .font_size
            .used_px(used_font_size(parent), used_font_size(root.outside())),
    );
}

fn compute_line_height(
    computed: &mut ComputedValues,
    parent: &ComputedValues,
    root: Root<'_>,
    passes: &mut Passes<'_>,
) {
    let LineHeight::Value(value) = computed.line_height else {
        return;
    };
    if absolute_px(value).is_none() {
        let (font, root_font) = match root {
            Root::Itself => {
                let own = Font::with_lines_of(&INITIAL);
                (own, own)
            },
            Root::Other(_) => (Font::with_lines_of(parent), root.font()),
        };
        passes.run(
            computed,
            font,
            root_font,
            Unknown::Assume,
            |own, environment| {
                if let LineHeight::Value(value) = own.line_height {
                    own.line_height = LineHeight::Value(value.resolve_relative(environment));
                }
            },
        );
    }
    if let LineHeight::Value(value) = computed.line_height {
        let size = used_font_size(computed);
        computed.line_height = LineHeight::Value(LengthPercentage::Length(Length::px(
            value
                .to_px(size, used_font_size(root.outside()), size)
                .max(0.0),
        )));
    }
}

pub(super) fn measure(
    computed: &mut ComputedValues,
    root: Root<'_>,
    viewport: ViewportSizes,
    text: &mut TextSystem,
) {
    let mut passes = Passes {
        environment: RelativeLengthEnvironment::viewport(viewport)
            .with_vertical_writing(computed.writing_mode.is_vertical()),
        text: Some(text),
        missing: MissingLengths::default(),
    };
    passes.run(computed, Font::OWN, root.font(), Unknown::Keep, resolve);
}

pub(super) fn is_open(style: &ComputedValues, property: PropertyId) -> bool {
    let noted = Cell::new(MissingLengths::default());
    let nothing = RelativeLengthEnvironment::viewport(ViewportSizes::uniform(0.0, 0.0));
    style
        .get(property)
        .resolve_relative_lengths(nothing.noting(&noted));
    noted.get().any()
}

pub(super) fn font_lengths(
    style: &ComputedValues,
    wanted: impl Iterator<Item = FontLength>,
    text: Option<&mut TextSystem>,
) -> FontLengths {
    let known = Font::OWN.known(style);
    match text {
        Some(text) => Font::OWN.measure(known, wanted, style, text),
        None => known,
    }
}
