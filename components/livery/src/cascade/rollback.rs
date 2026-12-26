use super::{CascadeLayer, Origin, Priority};

/// How far `revert`, `revert-layer` and `revert-rule` take a property back.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rollback {
    Origin,
    Layer,
    Rule,
}

/// The keywords that every property takes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WideKeyword {
    Initial,
    Inherit,
    Unset,
    Revert(Rollback),
}

impl WideKeyword {
    pub fn parse(input: &str) -> Option<Self> {
        let input = input.trim();
        [
            Self::Initial,
            Self::Inherit,
            Self::Unset,
            Self::Revert(Rollback::Origin),
            Self::Revert(Rollback::Layer),
            Self::Revert(Rollback::Rule),
        ]
        .into_iter()
        .find(|keyword| input.eq_ignore_ascii_case(keyword.as_str()))
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::Inherit => "inherit",
            Self::Unset => "unset",
            Self::Revert(Rollback::Origin) => "revert",
            Self::Revert(Rollback::Layer) => "revert-layer",
            Self::Revert(Rollback::Rule) => "revert-rule",
        }
    }
}

/// What the declarations of one property have taken out of its cascade.
#[derive(Default)]
pub(super) struct RolledBack(Vec<Without>);

enum Without {
    OriginsFrom(u8),
    /// The layer with this level, and all that comes between its normal and its important rules.
    LevelsFrom(Origin, (u32, CascadeLayer)),
    StyleAttribute,
    Rule(Origin, u64),
}

/// Presentational hints give way together with the rules of the author.
fn rank(origin: Origin) -> u8 {
    match origin {
        Origin::UserAgent => 0,
        Origin::User => 1,
        Origin::AuthorPresentationalHint | Origin::Author => 2,
    }
}

impl RolledBack {
    pub(super) fn take_out(&mut self, declaration: &Priority, how: Rollback) {
        let origin = declaration.origin;
        self.0.push(match how {
            Rollback::Origin => Without::OriginsFrom(rank(origin)),
            _ if declaration.layer == CascadeLayer::Attached => Without::StyleAttribute,
            Rollback::Layer => Without::LevelsFrom(origin, declaration.level()),
            Rollback::Rule => Without::Rule(origin, declaration.rule()),
        });
    }

    /// The first in the cascade order among the declarations that are left.
    pub(super) fn first_left<T>(
        &self,
        declarations: impl Iterator<Item = (Priority, T)>,
    ) -> Option<(Priority, T)> {
        declarations
            .filter(|(priority, _)| !self.holds(priority))
            .max_by_key(|(priority, _)| *priority)
    }

    pub(super) fn holds(&self, declaration: &Priority) -> bool {
        self.0.iter().any(|without| match *without {
            Without::OriginsFrom(lowest) => rank(declaration.origin) >= lowest,
            Without::LevelsFrom(origin, lowest) => {
                origin == declaration.origin && declaration.level() >= lowest
            },
            Without::StyleAttribute => declaration.layer == CascadeLayer::Attached,
            Without::Rule(origin, rule) => {
                declaration.layer != CascadeLayer::Attached
                    && (origin, rule) == (declaration.origin, declaration.rule())
            },
        })
    }
}
