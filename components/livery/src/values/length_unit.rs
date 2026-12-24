use super::{
    RelativeLengthEnvironment,
    environment::{FontLength, FontOwner},
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u8)]
pub enum LengthUnit {
    Px,
    Em,
    Rem,
    In,
    Cm,
    Mm,
    Q,
    Pt,
    Pc,
    Vw,
    Vh,
    Vi,
    Vb,
    Vmin,
    Vmax,
    Svw,
    Svh,
    Svi,
    Svb,
    Svmin,
    Svmax,
    Lvw,
    Lvh,
    Lvi,
    Lvb,
    Lvmin,
    Lvmax,
    Dvw,
    Dvh,
    Dvi,
    Dvb,
    Dvmin,
    Dvmax,
    Cqw,
    Cqh,
    Cqi,
    Cqb,
    Cqmin,
    Cqmax,
    Ch,
    Cap,
    Ex,
    Ic,
    Lh,
    Rch,
    Rcap,
    Rex,
    Ric,
    Rlh,
}

const NAMES: [(LengthUnit, &str); 49] = [
    (LengthUnit::Px, "px"),
    (LengthUnit::Em, "em"),
    (LengthUnit::Rem, "rem"),
    (LengthUnit::In, "in"),
    (LengthUnit::Cm, "cm"),
    (LengthUnit::Mm, "mm"),
    (LengthUnit::Q, "q"),
    (LengthUnit::Pt, "pt"),
    (LengthUnit::Pc, "pc"),
    (LengthUnit::Vw, "vw"),
    (LengthUnit::Vh, "vh"),
    (LengthUnit::Vi, "vi"),
    (LengthUnit::Vb, "vb"),
    (LengthUnit::Vmin, "vmin"),
    (LengthUnit::Vmax, "vmax"),
    (LengthUnit::Svw, "svw"),
    (LengthUnit::Svh, "svh"),
    (LengthUnit::Svi, "svi"),
    (LengthUnit::Svb, "svb"),
    (LengthUnit::Svmin, "svmin"),
    (LengthUnit::Svmax, "svmax"),
    (LengthUnit::Lvw, "lvw"),
    (LengthUnit::Lvh, "lvh"),
    (LengthUnit::Lvi, "lvi"),
    (LengthUnit::Lvb, "lvb"),
    (LengthUnit::Lvmin, "lvmin"),
    (LengthUnit::Lvmax, "lvmax"),
    (LengthUnit::Dvw, "dvw"),
    (LengthUnit::Dvh, "dvh"),
    (LengthUnit::Dvi, "dvi"),
    (LengthUnit::Dvb, "dvb"),
    (LengthUnit::Dvmin, "dvmin"),
    (LengthUnit::Dvmax, "dvmax"),
    (LengthUnit::Cqw, "cqw"),
    (LengthUnit::Cqh, "cqh"),
    (LengthUnit::Cqi, "cqi"),
    (LengthUnit::Cqb, "cqb"),
    (LengthUnit::Cqmin, "cqmin"),
    (LengthUnit::Cqmax, "cqmax"),
    (LengthUnit::Ch, "ch"),
    (LengthUnit::Cap, "cap"),
    (LengthUnit::Ex, "ex"),
    (LengthUnit::Ic, "ic"),
    (LengthUnit::Lh, "lh"),
    (LengthUnit::Rch, "rch"),
    (LengthUnit::Rcap, "rcap"),
    (LengthUnit::Rex, "rex"),
    (LengthUnit::Ric, "ric"),
    (LengthUnit::Rlh, "rlh"),
];

const _: () = {
    let mut code = 0;
    while code < NAMES.len() {
        assert!(NAMES[code].0 as usize == code);
        code += 1;
    }
};

impl LengthUnit {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        NAMES
            .iter()
            .find_map(|(unit, known)| name.eq_ignore_ascii_case(known).then_some(*unit))
    }

    pub(super) const fn from_code(code: u8) -> Self {
        NAMES[code as usize].0
    }

    pub(crate) const fn suffix(self) -> &'static str {
        NAMES[self as usize].1
    }

    const fn font_length(self) -> Option<(FontOwner, FontLength)> {
        use FontLength::{CapHeight, IdeographAdvance, LineHeight, Size, XHeight, ZeroAdvance};
        use FontOwner::{Element, Root};
        Some(match self {
            Self::Em => (Element, Size),
            Self::Ch => (Element, ZeroAdvance),
            Self::Cap => (Element, CapHeight),
            Self::Ex => (Element, XHeight),
            Self::Ic => (Element, IdeographAdvance),
            Self::Lh => (Element, LineHeight),
            Self::Rem => (Root, Size),
            Self::Rch => (Root, ZeroAdvance),
            Self::Rcap => (Root, CapHeight),
            Self::Rex => (Root, XHeight),
            Self::Ric => (Root, IdeographAdvance),
            Self::Rlh => (Root, LineHeight),
            _ => return None,
        })
    }

    pub const fn to_px(self, value: f32, em: f32, rem: f32) -> f32 {
        value
            * match self {
                Self::Px => 1.0,
                Self::In => 96.0,
                Self::Cm => 96.0 / 2.54,
                Self::Mm => 96.0 / 25.4,
                Self::Q => 96.0 / 101.6,
                Self::Pt => 96.0 / 72.0,
                Self::Pc => 16.0,
                _ => match self.font_length() {
                    Some((FontOwner::Element, length)) => em * length.share_of_size(),
                    Some((FontOwner::Root, length)) => rem * length.share_of_size(),
                    None => {
                        debug_assert!(false, "a length used before its container or viewport");
                        0.0
                    },
                },
            }
    }

    pub const fn is_viewport_relative(self) -> bool {
        let code = self as u8;
        code >= Self::Vw as u8 && code <= Self::Dvmax as u8
    }

    pub const fn is_container_relative(self) -> bool {
        let code = self as u8;
        code >= Self::Cqw as u8 && code <= Self::Cqmax as u8
    }

    pub const fn is_absolute(self) -> bool {
        !self.is_relative() && !matches!(self, Self::Em | Self::Rem)
    }

    pub const fn is_relative(self) -> bool {
        self as u8 >= Self::Vw as u8
    }

    pub(super) fn resolve(
        self,
        value: f32,
        environment: RelativeLengthEnvironment,
    ) -> Option<f32> {
        if self.is_absolute() {
            return Some(self.to_px(value, 0.0, 0.0));
        }
        if let Some((owner, length)) = self.font_length() {
            return environment
                .font_length(owner, length)
                .map(|length| value * length);
        }
        self.percentage_basis(environment)
            .map(|basis| value * basis / 100.0)
    }

    fn percentage_basis(self, environment: RelativeLengthEnvironment) -> Option<f32> {
        let large = environment.viewport.large;
        let small = environment.viewport.small;
        let dynamic = environment.viewport.dynamic;
        let vertical = environment.vertical_writing;
        match self {
            Self::Vw | Self::Lvw => Some(large.width),
            Self::Vh | Self::Lvh => Some(large.height),
            Self::Vi | Self::Lvi => Some(environment.inline_of(large)),
            Self::Vb | Self::Lvb => Some(environment.block_of(large)),
            Self::Vmin | Self::Lvmin => Some(large.width.min(large.height)),
            Self::Vmax | Self::Lvmax => Some(large.width.max(large.height)),
            Self::Svw => Some(small.width),
            Self::Svh => Some(small.height),
            Self::Svi => Some(environment.inline_of(small)),
            Self::Svb => Some(environment.block_of(small)),
            Self::Svmin => Some(small.width.min(small.height)),
            Self::Svmax => Some(small.width.max(small.height)),
            Self::Dvw => Some(dynamic.width),
            Self::Dvh => Some(dynamic.height),
            Self::Dvi => Some(environment.inline_of(dynamic)),
            Self::Dvb => Some(environment.block_of(dynamic)),
            Self::Dvmin => Some(dynamic.width.min(dynamic.height)),
            Self::Dvmax => Some(dynamic.width.max(dynamic.height)),
            Self::Cqw => environment.of_container(false),
            Self::Cqh => environment.of_container(true),
            Self::Cqi => environment.of_container(vertical),
            Self::Cqb => environment.of_container(!vertical),
            Self::Cqmin => Some(
                environment
                    .of_container(false)?
                    .min(environment.of_container(true)?),
            ),
            Self::Cqmax => Some(
                environment
                    .of_container(false)?
                    .max(environment.of_container(true)?),
            ),
            _ => None,
        }
    }
}
