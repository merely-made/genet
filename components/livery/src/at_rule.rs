use cssparser::{Parser, Token};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AtRuleName {
    Charset,
    Container,
    CounterStyle,
    FontFace,
    FontPaletteValues,
    Import,
    Keyframes,
    Layer,
    Media,
    Namespace,
    Page,
    Property,
    Scope,
    StartingStyle,
    Supports,
    Viewport,
}

const NAMES: [(&str, AtRuleName); 17] = [
    ("charset", AtRuleName::Charset),
    ("container", AtRuleName::Container),
    ("counter-style", AtRuleName::CounterStyle),
    ("font-face", AtRuleName::FontFace),
    ("font-palette-values", AtRuleName::FontPaletteValues),
    ("import", AtRuleName::Import),
    ("keyframes", AtRuleName::Keyframes),
    ("-webkit-keyframes", AtRuleName::Keyframes),
    ("layer", AtRuleName::Layer),
    ("media", AtRuleName::Media),
    ("namespace", AtRuleName::Namespace),
    ("page", AtRuleName::Page),
    ("property", AtRuleName::Property),
    ("scope", AtRuleName::Scope),
    ("starting-style", AtRuleName::StartingStyle),
    ("supports", AtRuleName::Supports),
    ("viewport", AtRuleName::Viewport),
];

impl AtRuleName {
    pub(crate) fn named(keyword: &str) -> Option<Self> {
        NAMES
            .iter()
            .find(|(name, _)| keyword.eq_ignore_ascii_case(name))
            .map(|(_, name)| *name)
    }

    pub(crate) fn split(source: &str) -> (Option<Self>, &str) {
        let mut input = Parser::new(source);
        let name = match input.next_including_whitespace() {
            Ok(Token::AtKeyword(keyword)) => Self::named(keyword),
            _ => None,
        };
        (name, source[input.position().byte_index()..].trim())
    }

    pub(crate) fn is_group(self) -> bool {
        matches!(
            self,
            Self::Container
                | Self::Layer
                | Self::Media
                | Self::Scope
                | Self::StartingStyle
                | Self::Supports
        )
    }

    pub(crate) fn has_a_block(self) -> bool {
        !matches!(self, Self::Charset | Self::Import | Self::Namespace)
    }

    pub(crate) fn is_supported(self) -> bool {
        matches!(
            self,
            Self::Container
                | Self::CounterStyle
                | Self::FontFace
                | Self::Import
                | Self::Keyframes
                | Self::Layer
                | Self::Media
                | Self::Namespace
                | Self::Supports
        )
    }
}
