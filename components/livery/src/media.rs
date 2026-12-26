mod features;
mod query;

use crate::values::{Color, SystemColor};

pub use crate::values::{ColorScheme, NormalScheme};
pub use query::{MediaQuery, MediaQueryList};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum MediaType {
    Screen,
    Print,
}

impl MediaType {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Print => "print",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemPalette {
    colors: [[Color; SystemColor::COUNT]; 2],
}

impl SystemPalette {
    pub fn get(self, scheme: ColorScheme, color: SystemColor) -> Color {
        self.colors[scheme_index(scheme)][system_color_index(color)]
    }

    pub fn set(&mut self, scheme: ColorScheme, color: SystemColor, value: Color) {
        self.colors[scheme_index(scheme)][system_color_index(color)] = value;
    }
}

impl Default for SystemPalette {
    fn default() -> Self {
        Self {
            colors: [
                std::array::from_fn(|index| {
                    default_system_color(ColorScheme::Light, SystemColor::ALL[index])
                }),
                std::array::from_fn(|index| {
                    default_system_color(ColorScheme::Dark, SystemColor::ALL[index])
                }),
            ],
        }
    }
}

fn scheme_index(scheme: ColorScheme) -> usize {
    match scheme {
        ColorScheme::Light => 0,
        ColorScheme::Dark => 1,
    }
}

fn system_color_index(color: SystemColor) -> usize {
    SystemColor::ALL
        .iter()
        .position(|candidate| *candidate == color)
        .expect("every SystemColor has a palette index")
}

fn default_system_color(scheme: ColorScheme, color: SystemColor) -> Color {
    let (red, green, blue) = match scheme {
        ColorScheme::Light => match color {
            SystemColor::Canvas | SystemColor::ButtonFace | SystemColor::Field => (255, 255, 255),
            SystemColor::LinkText => (0, 0, 238),
            SystemColor::VisitedText => (85, 26, 139),
            SystemColor::ActiveText => (255, 0, 0),
            SystemColor::GrayText => (102, 102, 102),
            SystemColor::Highlight | SystemColor::SelectedItem | SystemColor::AccentColor => {
                (33, 96, 205)
            },
            SystemColor::HighlightText
            | SystemColor::SelectedItemText
            | SystemColor::AccentColorText => (255, 255, 255),
            SystemColor::Mark => (255, 255, 0),
            _ => (0, 0, 0),
        },
        ColorScheme::Dark => match color {
            SystemColor::Canvas | SystemColor::ButtonFace | SystemColor::Field => (18, 18, 18),
            SystemColor::CanvasText | SystemColor::ButtonText | SystemColor::FieldText => {
                (245, 245, 245)
            },
            SystemColor::ButtonBorder => (140, 140, 140),
            SystemColor::LinkText => (85, 171, 255),
            SystemColor::VisitedText => (202, 137, 255),
            SystemColor::ActiveText => (255, 112, 112),
            SystemColor::GrayText => (169, 169, 169),
            SystemColor::Highlight | SystemColor::SelectedItem | SystemColor::AccentColor => {
                (80, 135, 230)
            },
            SystemColor::HighlightText
            | SystemColor::SelectedItemText
            | SystemColor::AccentColorText => (255, 255, 255),
            SystemColor::Mark => (255, 225, 0),
            SystemColor::MarkText => (0, 0, 0),
        },
    };
    Color::srgb8(red, green, blue, 1.0)
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ReducedMotion {
    NoPreference,
    Reduce,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ContrastPreference {
    NoPreference,
    More,
    Less,
    Custom,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ReducedTransparency {
    NoPreference,
    Reduce,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum InvertedColors {
    None,
    Inverted,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ForcedColors {
    None,
    Active,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DisplayMode {
    Browser,
    Standalone,
    MinimalUi,
    Fullscreen,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Scripting {
    None,
    InitialOnly,
    Enabled,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ColorGamut {
    Srgb,
    P3,
    Rec2020,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum UpdateFrequency {
    None,
    Slow,
    Fast,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PointerAccuracy {
    None,
    Coarse,
    Fine,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct PointerCapabilities {
    pub accuracy: PointerAccuracy,
    pub hover: bool,
}

impl PointerCapabilities {
    pub const NONE: Self = Self {
        accuracy: PointerAccuracy::None,
        hover: false,
    };
    pub const TOUCH: Self = Self {
        accuracy: PointerAccuracy::Coarse,
        hover: false,
    };
    pub const MOUSE: Self = Self {
        accuracy: PointerAccuracy::Fine,
        hover: true,
    };
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct AnyPointerCapabilities {
    pub coarse: bool,
    pub fine: bool,
    pub hover: bool,
}

impl AnyPointerCapabilities {
    pub const NONE: Self = Self {
        coarse: false,
        fine: false,
        hover: false,
    };
    pub const MOUSE: Self = Self {
        coarse: false,
        fine: true,
        hover: true,
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportSize {
    pub width: f32,
    pub height: f32,
}

impl ViewportSize {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportSizes {
    pub small: ViewportSize,
    pub large: ViewportSize,
    pub dynamic: ViewportSize,
}

impl ViewportSizes {
    pub const fn uniform(width: f32, height: f32) -> Self {
        let size = ViewportSize::new(width, height);
        Self {
            small: size,
            large: size,
            dynamic: size,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Device {
    pub media_type: MediaType,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub viewport_sizes: ViewportSizes,
    pub screen_size: Option<ViewportSize>,
    pub resolution: f32,
    pub color_scheme: ColorScheme,
    pub normal_scheme: NormalScheme,
    pub system_palette: SystemPalette,
    pub reduced_motion: ReducedMotion,
    pub contrast: ContrastPreference,
    pub reduced_transparency: ReducedTransparency,
    pub inverted_colors: InvertedColors,
    pub forced_colors: ForcedColors,
    pub display_mode: DisplayMode,
    pub scripting: Scripting,
    pub color_gamut: ColorGamut,
    pub update: UpdateFrequency,
    pub primary_pointer: PointerCapabilities,
    pub any_pointer: AnyPointerCapabilities,
}

impl Device {
    pub fn screen(viewport_width: f32, viewport_height: f32) -> Self {
        Self {
            media_type: MediaType::Screen,
            viewport_width,
            viewport_height,
            viewport_sizes: ViewportSizes::uniform(viewport_width, viewport_height),
            screen_size: None,
            resolution: 1.0,
            color_scheme: ColorScheme::Light,
            normal_scheme: NormalScheme::HostPreference,
            system_palette: SystemPalette::default(),
            reduced_motion: ReducedMotion::NoPreference,
            contrast: ContrastPreference::NoPreference,
            reduced_transparency: ReducedTransparency::NoPreference,
            inverted_colors: InvertedColors::None,
            forced_colors: ForcedColors::None,
            display_mode: DisplayMode::Browser,
            scripting: Scripting::Enabled,
            color_gamut: ColorGamut::Srgb,
            update: UpdateFrequency::Fast,
            primary_pointer: PointerCapabilities::MOUSE,
            any_pointer: AnyPointerCapabilities::MOUSE,
        }
    }

    pub fn screen_size(&self) -> ViewportSize {
        self.screen_size
            .unwrap_or(ViewportSize::new(self.viewport_width, self.viewport_height))
    }

    pub fn is_portrait(&self) -> bool {
        self.viewport_height >= self.viewport_width
    }

    pub fn is_paged(&self) -> bool {
        self.media_type == MediaType::Print
    }

    pub fn without_scripts(self) -> Self {
        Self {
            scripting: Scripting::None,
            ..self
        }
    }

    pub fn set_viewport_size(&mut self, width: f32, height: f32) {
        self.viewport_width = width;
        self.viewport_height = height;
        self.viewport_sizes = ViewportSizes::uniform(width, height);
    }

    pub fn set_viewport_sizes(&mut self, sizes: ViewportSizes) {
        self.viewport_width = sizes.dynamic.width;
        self.viewport_height = sizes.dynamic.height;
        self.viewport_sizes = sizes;
    }

    pub fn preferred_color_scheme(&self) -> ColorScheme { self.color_scheme }
    pub fn normal_scheme(&self) -> NormalScheme { self.normal_scheme }
    pub fn set_normal_scheme(&mut self, scheme: NormalScheme) { self.normal_scheme = scheme; }
    pub fn set_preferred_color_scheme(&mut self, scheme: ColorScheme) { self.color_scheme = scheme; }

    pub fn set_system_palette(&mut self, palette: SystemPalette) {
        self.system_palette = palette;
    }
}
