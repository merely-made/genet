use std::sync::Arc;

use crate::attr::Attribute;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Combinator {
    Descendant,
    Child,
    NextSibling,
    LaterSibling,
    SlotAssignment,
    Part,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NthKind {
    Child,
    LastChild,
    OfType,
    LastOfType,
}

impl NthKind {
    pub(crate) fn of_type(self) -> bool {
        matches!(self, Self::OfType | Self::LastOfType)
    }

    pub(crate) fn counts_from_end(self) -> bool {
        matches!(self, Self::LastChild | Self::LastOfType)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Nth<P> {
    pub(crate) kind: NthKind,
    pub(crate) a: i32,
    pub(crate) b: i32,
    pub(crate) of: Vec<Selector<P>>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum GeneratedPseudo {
    Before,
    After,
    FirstLetter,
    Backdrop,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Simple<P> {
    Universal,
    Namespace(Arc<str>),
    LocalName {
        name: Box<str>,
        lower: Box<str>,
    },
    Id(Box<str>),
    Class(Box<str>),
    Attribute(Attribute),
    Root,
    Empty,
    Scope,
    Nth(Nth<P>),
    Only {
        of_type: bool,
    },
    Not(Vec<Selector<P>>),
    Is(Vec<Selector<P>>),
    Where(Vec<Selector<P>>),
    Has(Vec<Selector<P>>),
    Anchor,
    Nesting(Option<Arc<[Selector<P>]>>),
    Host(Option<Box<Selector<P>>>),
    Slotted(Box<Selector<P>>),
    Part(Vec<Box<str>>),
    State(P),
    Generated(GeneratedPseudo),
    /// A pseudo-element that is known by name only, and so never has a box to style.
    Unseen(Box<str>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reach {
    Inner,
    Host,
    Slotted,
    Part,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key<'a> {
    Id(&'a str),
    Class(&'a str),
    LocalName(&'a str),
    Universal,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Selector<P> {
    pub(crate) compounds: Vec<Vec<Simple<P>>>,
    pub(crate) combinators: Vec<Combinator>,
    specificity: u32,
    pub(crate) nests_host: bool,
    pub(crate) expansion: u32,
}

const MAX_10BIT: u32 = (1 << 10) - 1;

#[derive(Clone, Copy, Default)]
struct Counts {
    id: u32,
    class: u32,
    element: u32,
}

impl Counts {
    fn pack(self) -> u32 {
        self.id.min(MAX_10BIT) << 20 | self.class.min(MAX_10BIT) << 10 | self.element.min(MAX_10BIT)
    }

    fn unpack(value: u32) -> Self {
        Self {
            id: value >> 20 & MAX_10BIT,
            class: value >> 10 & MAX_10BIT,
            element: value & MAX_10BIT,
        }
    }

    fn add(&mut self, other: Self) {
        self.id += other.id;
        self.class += other.class;
        self.element += other.element;
    }
}

fn max_specificity<P>(list: &[Selector<P>]) -> Counts {
    Counts::unpack(list.iter().map(|s| s.specificity).max().unwrap_or(0))
}

impl<P> Simple<P> {
    pub(crate) fn arguments(&self) -> &[Selector<P>] {
        match self {
            Self::Not(list) | Self::Is(list) | Self::Where(list) | Self::Has(list) => list,
            Self::Nesting(Some(list)) => list,
            Self::Nth(nth) => &nth.of,
            Self::Host(Some(inner)) | Self::Slotted(inner) => std::slice::from_ref(inner),
            _ => &[],
        }
    }
}

impl<P> Selector<P> {
    pub(crate) fn new(compounds: Vec<Vec<Simple<P>>>, combinators: Vec<Combinator>) -> Self {
        let mut counts = Counts::default();
        for simple in compounds.iter().flatten() {
            match simple {
                Simple::Universal
                | Simple::Namespace(_)
                | Simple::Where(_)
                | Simple::Anchor
                | Simple::Nesting(None) => {},
                Simple::LocalName { .. }
                | Simple::Part(_)
                | Simple::Generated(_)
                | Simple::Unseen(_) => counts.element += 1,
                Simple::Id(_) => counts.id += 1,
                Simple::Class(_)
                | Simple::Attribute(_)
                | Simple::Root
                | Simple::Empty
                | Simple::Scope
                | Simple::Only { .. }
                | Simple::State(_) => counts.class += 1,
                Simple::Nth(nth) => {
                    counts.class += 1;
                    counts.add(max_specificity(&nth.of));
                },
                Simple::Not(list) | Simple::Is(list) | Simple::Has(list) => {
                    counts.add(max_specificity(list))
                },
                Simple::Nesting(Some(list)) => counts.add(max_specificity(list)),
                Simple::Host(inner) => {
                    counts.class += 1;
                    if let Some(inner) = inner {
                        counts.add(Counts::unpack(inner.specificity));
                    }
                },
                Simple::Slotted(inner) => {
                    counts.element += 1;
                    counts.add(Counts::unpack(inner.specificity));
                },
            }
        }
        let nests_host = compounds[0].iter().any(|simple| {
            matches!(simple, Simple::Nesting(Some(list))
                if list.iter().any(|s| s.names_host() || s.nests_host))
        });
        let expansion = compounds.iter().flatten().fold(0_u32, |total, simple| {
            simple
                .arguments()
                .iter()
                .fold(total.saturating_add(1), |total, s| {
                    total.saturating_add(s.expansion)
                })
        });
        Self {
            compounds,
            combinators,
            specificity: counts.pack(),
            nests_host,
            expansion,
        }
    }

    pub fn specificity(&self) -> u32 {
        self.specificity
    }

    pub fn subject(&self) -> &[Simple<P>] {
        &self.compounds[0]
    }

    pub fn generated_pseudo(&self) -> Option<GeneratedPseudo> {
        self.subject().iter().find_map(|simple| match simple {
            Simple::Generated(pseudo) => Some(*pseudo),
            _ => None,
        })
    }

    pub(crate) fn ends_in_pseudo_element(&self) -> bool {
        self.subject().iter().any(|s| {
            matches!(
                s,
                Simple::Generated(_) | Simple::Unseen(_) | Simple::Slotted(_) | Simple::Part(_)
            )
        })
    }

    pub fn reach(&self) -> Reach {
        let subject = self.subject();
        if subject.iter().any(|s| matches!(s, Simple::Slotted(_))) {
            Reach::Slotted
        } else if subject.iter().any(|s| matches!(s, Simple::Part(_))) {
            Reach::Part
        } else if self.names_host() || self.nests_host {
            Reach::Host
        } else {
            Reach::Inner
        }
    }

    pub(crate) fn names_host(&self) -> bool {
        self.subject().iter().any(|s| matches!(s, Simple::Host(_)))
    }

    pub fn subject_key(&self) -> Key<'_> {
        if self.reach() != Reach::Inner {
            return Key::Universal;
        }
        let find = |pick: fn(&Simple<P>) -> Option<&str>| self.subject().iter().find_map(pick);
        if let Some(id) = find(|s| match s {
            Simple::Id(id) => Some(id),
            _ => None,
        }) {
            return Key::Id(id);
        }
        if let Some(class) = find(|s| match s {
            Simple::Class(class) => Some(class),
            _ => None,
        }) {
            return Key::Class(class);
        }
        if let Some(lower) = find(|s| match s {
            Simple::LocalName { lower, .. } => Some(lower),
            _ => None,
        }) {
            return Key::LocalName(lower);
        }
        for simple in self.subject() {
            if let Simple::Nesting(Some(list)) = simple
                && let [parent] = &**list
            {
                return parent.subject_key();
            }
        }
        Key::Universal
    }

    pub(crate) fn any_simple(&self, test: &impl Fn(&Simple<P>) -> bool) -> bool {
        self.any(&mut Vec::new(), &|selector| {
            selector.compounds.iter().flatten().any(test)
        })
    }

    fn any_combinator(&self, test: &impl Fn(Combinator) -> bool) -> bool {
        self.any(&mut Vec::new(), &|selector| {
            selector.combinators.iter().any(|c| test(*c))
        })
    }

    fn any(
        &self,
        visited: &mut Vec<*const Selector<P>>,
        test: &impl Fn(&Selector<P>) -> bool,
    ) -> bool {
        test(self)
            || self.compounds.iter().flatten().any(|simple| {
                if let Simple::Nesting(Some(parents)) = simple {
                    if visited.contains(&parents.as_ptr()) {
                        return false;
                    }
                    visited.push(parents.as_ptr());
                }
                simple.arguments().iter().any(|s| s.any(visited, test))
            })
    }

    pub fn depends_on_siblings(&self) -> bool {
        self.any_combinator(&|c| matches!(c, Combinator::NextSibling | Combinator::LaterSibling))
            || self.any_simple(&|s| matches!(s, Simple::Nth(nth) if !nth.of.is_empty()))
    }

    pub fn depends_on_structure(&self) -> bool {
        self.any_simple(&|s| matches!(s, Simple::Empty | Simple::Nth(_) | Simple::Only { .. } | Simple::Has(_)))
    }

    /// Whether a match can turn on the place of an ancestor among its siblings.
    pub fn place_reaches_descendants(&self) -> bool {
        let sibling = |c: &Combinator| matches!(c, Combinator::NextSibling | Combinator::LaterSibling);
        let near = self
            .combinators
            .iter()
            .position(|combinator| !sibling(combinator))
            .unwrap_or(self.combinators.len());
        let positional = |selector: &Selector<P>| {
            selector.depends_on_siblings() || selector.depends_on_structure()
        };
        self.combinators[near..].iter().any(sibling)
            || self.compounds.iter().enumerate().any(|(index, compound)| {
                compound.iter().any(|simple| {
                    let arguments = simple.arguments();
                    if index > near {
                        matches!(
                            simple,
                            Simple::Empty | Simple::Nth(_) | Simple::Only { .. } | Simple::Has(_)
                        ) || arguments.iter().any(positional)
                    } else if matches!(simple, Simple::Nesting(_)) {
                        arguments.iter().any(positional)
                    } else {
                        arguments.iter().any(Self::place_reaches_descendants)
                    }
                })
            })
    }

    pub fn depends_on_text_content(&self) -> bool {
        self.any_simple(&|s| matches!(s, Simple::Empty))
    }

    pub fn tests_attribute(&self, name: &str) -> bool {
        self.any_simple(
            &|s| matches!(s, Simple::Attribute(attr) if attr.name_lower.as_ref() == name),
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SelectorList<P>(pub(crate) Arc<[Selector<P>]>);

impl<P> SelectorList<P> {
    pub fn selectors(&self) -> &[Selector<P>] {
        &self.0
    }
}
