use cssparser::{ParseError, Parser};
use layout_dom_api::{
    ElementState, LayoutDom, TextDirection, element_language, heading_level, language_matches,
};

/// What a person or an address is doing to an element, which a host says.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum StatePseudoClass {
    Hover,
    Active,
    Focus,
    FocusWithin,
    FocusVisible,
    Target,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PseudoClass {
    State(StatePseudoClass),
    Element(ElementState),
    Language(Box<[Box<str>]>),
    /// `:dir()` with a direction, or with a word that is none and so never matches.
    Direction(Option<TextDirection>),
    HeadingLevel(Box<[i32]>),
    /// `:state()`, which no element has yet.
    Custom(Box<str>),
}

impl From<StatePseudoClass> for PseudoClass {
    fn from(state: StatePseudoClass) -> Self {
        Self::State(state)
    }
}

impl cadency::PseudoClass for PseudoClass {
    fn parse(name: &str) -> Option<Self> {
        Some(Self::State(match name {
            "hover" => StatePseudoClass::Hover,
            "active" => StatePseudoClass::Active,
            "focus" => StatePseudoClass::Focus,
            "focus-within" => StatePseudoClass::FocusWithin,
            "focus-visible" => StatePseudoClass::FocusVisible,
            "target" => StatePseudoClass::Target,
            _ => return ElementState::parse(name).map(Self::Element),
        }))
    }

    fn parse_functional(name: &str, arguments: &mut Parser<'_>) -> Option<Self> {
        match name {
            "lang" => list(arguments, |input| {
                input
                    .expect_ident_or_string()
                    .ok()
                    .map(|range| (&**range).into())
            })
            .map(Self::Language),
            "heading" => {
                list(arguments, |input| input.expect_integer().ok()).map(Self::HeadingLevel)
            },
            "dir" => {
                let word = arguments.expect_ident().ok()?;
                Some(Self::Direction(if word.eq_ignore_ascii_case("ltr") {
                    Some(TextDirection::Ltr)
                } else if word.eq_ignore_ascii_case("rtl") {
                    Some(TextDirection::Rtl)
                } else {
                    None
                }))
            },
            "state" => Some(Self::Custom((&**arguments.expect_ident().ok()?).into())),
            _ => None,
        }
    }
}

fn list<T>(
    arguments: &mut Parser<'_>,
    mut read: impl FnMut(&mut Parser<'_>) -> Option<T>,
) -> Option<Box<[T]>> {
    let one = |input: &mut Parser<'_>| read(input).ok_or_else(|| ParseError::<()>::custom(()));
    arguments.parse_comma_separated(one).ok().map(Into::into)
}

impl PseudoClass {
    /// Whether an element of `dom` matches, where `host` answers for what only a host knows.
    pub fn matches<D: LayoutDom + ?Sized>(
        &self,
        dom: &D,
        id: D::NodeId,
        host: impl FnOnce(StatePseudoClass) -> bool,
    ) -> bool {
        match self {
            Self::State(state) => host(*state),
            Self::Element(state) => state.holds(dom, id),
            Self::Language(ranges) => {
                let language = element_language(dom, id);
                ranges.iter().any(|range| language_matches(range, language))
            },
            Self::Direction(wanted) => {
                wanted.is_some_and(|wanted| TextDirection::of(dom, id) == wanted)
            },
            Self::HeadingLevel(levels) => heading_level(dom, id).is_some_and(|level| {
                levels
                    .iter()
                    .any(|wanted| u32::try_from(*wanted) == Ok(level))
            }),
            Self::Custom(name) => dom.has_own_state(id, name),
        }
    }
}
