use super::*;

type Choice = (&'static str, &'static [FontFeatureSetting]);
type Groups<const N: usize> = [&'static [Choice]; N];

const fn feature(tag: &[u8; 4], value: u16) -> FontFeatureSetting {
    FontFeatureSetting { tag: *tag, value }
}

const fn on(tag: &[u8; 4]) -> FontFeatureSetting {
    feature(tag, 1)
}

const fn off(tag: &[u8; 4]) -> FontFeatureSetting {
    feature(tag, 0)
}

const LIGATURES: Groups<4> = [
    &[
        ("common-ligatures", &[on(b"liga"), on(b"clig")]),
        ("no-common-ligatures", &[off(b"liga"), off(b"clig")]),
    ],
    &[
        ("discretionary-ligatures", &[on(b"dlig")]),
        ("no-discretionary-ligatures", &[off(b"dlig")]),
    ],
    &[
        ("historical-ligatures", &[on(b"hlig")]),
        ("no-historical-ligatures", &[off(b"hlig")]),
    ],
    &[
        ("contextual", &[on(b"calt")]),
        ("no-contextual", &[off(b"calt")]),
    ],
];

const NUMERIC: Groups<5> = [
    &[
        ("lining-nums", &[on(b"lnum")]),
        ("oldstyle-nums", &[on(b"onum")]),
    ],
    &[
        ("proportional-nums", &[on(b"pnum")]),
        ("tabular-nums", &[on(b"tnum")]),
    ],
    &[
        ("diagonal-fractions", &[on(b"frac")]),
        ("stacked-fractions", &[on(b"afrc")]),
    ],
    &[("ordinal", &[on(b"ordn")])],
    &[("slashed-zero", &[on(b"zero")])],
];

const EAST_ASIAN: Groups<3> = [
    &[
        ("jis78", &[on(b"jp78")]),
        ("jis83", &[on(b"jp83")]),
        ("jis90", &[on(b"jp90")]),
        ("jis04", &[on(b"jp04")]),
        ("simplified", &[on(b"smpl")]),
        ("traditional", &[on(b"trad")]),
    ],
    &[
        ("full-width", &[on(b"fwid")]),
        ("proportional-width", &[on(b"pwid")]),
    ],
    &[("ruby", &[on(b"ruby")])],
];

fn accept<const N: usize>(groups: &Groups<N>, chosen: &mut [u8; N], keyword: &str) -> bool {
    for (group, chosen) in groups.iter().zip(chosen) {
        let position = group
            .iter()
            .position(|(name, _)| name.eq_ignore_ascii_case(keyword));
        if let Some(index) = position {
            let first = *chosen == 0;
            *chosen = index as u8 + 1;
            return first;
        }
    }
    false
}

fn choices<const N: usize>(
    groups: &Groups<N>,
    chosen: [u8; N],
) -> impl Iterator<Item = &'static Choice> {
    groups
        .iter()
        .zip(chosen)
        .filter_map(|(group, chosen)| group.get(usize::from(chosen).checked_sub(1)?))
}

fn features<const N: usize>(
    groups: &Groups<N>,
    chosen: [u8; N],
) -> impl Iterator<Item = FontFeatureSetting> {
    choices(groups, chosen).flat_map(|(_, features)| features.iter().copied())
}

fn read<const N: usize>(groups: &Groups<N>, input: &str) -> Option<[u8; N]> {
    whole(input, |parser| {
        let mut chosen = [0; N];
        if named(parser, &[("normal", ())]).is_none() {
            while !parser.is_exhausted() {
                let keyword = parser.expect_ident().ok()?;
                accept(groups, &mut chosen, keyword).then_some(())?;
            }
            chosen.iter().any(|chosen| *chosen != 0).then_some(())?;
        }
        Some(chosen)
    })
}

fn write<const N: usize>(
    groups: &Groups<N>,
    chosen: [u8; N],
    formatter: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    let names = choices(groups, chosen)
        .map(|(name, _)| *name)
        .collect::<Vec<_>>();
    formatter.write_str(&match names.as_slice() {
        [] => "normal".to_owned(),
        names => names.join(" "),
    })
}

macro_rules! grouped_keywords {
    ($name:ident, $groups:ident: $count:literal, $expected:literal) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub struct $name([u8; $count]);

        impl $name {
            pub const NORMAL: Self = Self([0; $count]);

            pub(super) fn accept(&mut self, keyword: &str) -> bool {
                accept(&$groups, &mut self.0, keyword)
            }

            pub fn features(self) -> impl Iterator<Item = FontFeatureSetting> {
                features(&$groups, self.0)
            }
        }

        impl FromStr for $name {
            type Err = ParseError;

            fn from_str(input: &str) -> Result<Self, Self::Err> {
                read(&$groups, input)
                    .map(Self)
                    .ok_or_else(|| ParseError::expected($expected))
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write(&$groups, self.0, formatter)
            }
        }
    };
}

grouped_keywords!(
    FontVariantNumeric,
    NUMERIC: 5,
    "normal, or one numeric keyword of each kind"
);
grouped_keywords!(
    FontVariantEastAsian,
    EAST_ASIAN: 3,
    "normal, or one East Asian keyword of each kind"
);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FontVariantLigatures {
    None,
    Choices([u8; 4]),
}

impl FontVariantLigatures {
    pub const NORMAL: Self = Self::Choices([0; 4]);

    pub(super) fn accept(&mut self, keyword: &str) -> bool {
        match self {
            Self::None => false,
            Self::Choices(chosen) => accept(&LIGATURES, chosen, keyword),
        }
    }

    pub fn features(self) -> impl Iterator<Item = FontFeatureSetting> {
        let chosen = match self {
            Self::None => [2; 4],
            Self::Choices(chosen) => chosen,
        };
        features(&LIGATURES, chosen)
    }
}

impl FromStr for FontVariantLigatures {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, |parser| named(parser, &[("none", Self::None)]))
            .or_else(|| read(&LIGATURES, input).map(Self::Choices))
            .ok_or_else(|| {
                ParseError::expected("normal, none, or one ligature keyword of each kind")
            })
    }
}

impl fmt::Display for FontVariantLigatures {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::Choices(chosen) => write(&LIGATURES, *chosen, formatter),
        }
    }
}

keyword_value! {
    pub enum FontVariantCaps {
        Normal => "normal",
        SmallCaps => "small-caps",
        AllSmallCaps => "all-small-caps",
        PetiteCaps => "petite-caps",
        AllPetiteCaps => "all-petite-caps",
        Unicase => "unicase",
        TitlingCaps => "titling-caps",
    }
}

impl FontVariantCaps {
    pub fn features(self) -> impl Iterator<Item = FontFeatureSetting> {
        const SMALL: &[FontFeatureSetting] = &[on(b"smcp"), on(b"c2sc")];
        const PETITE: &[FontFeatureSetting] = &[on(b"pcap"), on(b"c2pc")];
        let features: &'static [FontFeatureSetting] = match self {
            Self::Normal => &[],
            Self::SmallCaps => &SMALL[..1],
            Self::AllSmallCaps => SMALL,
            Self::PetiteCaps => &PETITE[..1],
            Self::AllPetiteCaps => PETITE,
            Self::Unicase => const { &[on(b"unic")] },
            Self::TitlingCaps => const { &[on(b"titl")] },
        };
        features.iter().copied()
    }
}

keyword_value! {
    pub enum FontVariantPosition {
        Normal => "normal",
        Sub => "sub",
        Super => "super",
    }
}

impl FontVariantPosition {
    pub fn features(self) -> impl Iterator<Item = FontFeatureSetting> {
        match self {
            Self::Normal => None,
            Self::Sub => Some(on(b"subs")),
            Self::Super => Some(on(b"sups")),
        }
        .into_iter()
    }
}

keyword_value! {
    pub enum FontVariantAlternates {
        Normal => "normal",
        HistoricalForms => "historical-forms",
    }
}

impl FontVariantAlternates {
    pub fn features(self) -> impl Iterator<Item = FontFeatureSetting> {
        (self == Self::HistoricalForms)
            .then_some(on(b"hist"))
            .into_iter()
    }
}
