use std::fmt;

use cssparser::{Parser, Token, serialize_identifier};

use super::Conditions;
use crate::cascade::{CascadeLayer, WideKeyword};

/// The name of a cascade layer, `outer.inner` for one inside of another.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LayerName(Vec<String>);

impl LayerName {
    pub fn parse(source: &str) -> Option<Self> {
        let mut input = Parser::new(source);
        let name = Self::read(&mut input)?;
        input.is_exhausted().then_some(name)
    }

    pub(super) fn parse_list(source: &str) -> Option<Vec<Self>> {
        let mut input = Parser::new(source);
        let mut names = vec![Self::read(&mut input)?];
        while !input.is_exhausted() {
            input.expect_comma().ok()?;
            names.push(Self::read(&mut input)?);
        }
        Some(names)
    }

    pub(super) fn read(input: &mut Parser<'_>) -> Option<Self> {
        let mut parts = Vec::new();
        input.skip_whitespace();
        loop {
            match input.next_including_whitespace_and_comments() {
                Ok(Token::Ident(part)) if WideKeyword::parse(part).is_none() => {
                    parts.push(part.to_string());
                },
                _ => return None,
            }
            let goes_on =
                input.try_parse(
                    |input| match input.next_including_whitespace_and_comments() {
                        Ok(Token::Delim('.')) => Ok(()),
                        _ => Err(()),
                    },
                );
            if goes_on.is_err() {
                return Some(Self(parts));
            }
        }
    }
}

impl fmt::Display for LayerName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, part) in self.0.iter().enumerate() {
            if index > 0 {
                formatter.write_str(".")?;
            }
            serialize_identifier(part, formatter)?;
        }
        Ok(())
    }
}

/// A layer at a place of a sheet that opens or names it.
#[derive(Clone, Debug, PartialEq)]
pub struct DeclaredLayer {
    pub(super) item: usize,
    pub(super) outer: Option<usize>,
    pub(super) name: Option<LayerName>,
    pub(super) conditions: Conditions,
}

impl DeclaredLayer {
    /// The place of the rule among the items of its sheet.
    pub fn item(&self) -> usize {
        self.item
    }

    /// The layer around this one in the list of its sheet.
    pub fn outer(&self) -> Option<usize> {
        self.outer
    }

    /// The name inside of the outer layer. A layer without one is a different one at every place.
    pub fn name(&self) -> Option<&LayerName> {
        self.name.as_ref()
    }

    pub fn conditions(&self) -> &Conditions {
        &self.conditions
    }
}

/// The cascade layers of one tree in the order in which they are declared.
#[derive(Clone, Debug)]
pub struct LayerTree {
    layers: Vec<Vec<(Option<String>, usize)>>,
}

impl Default for LayerTree {
    fn default() -> Self {
        Self {
            layers: vec![Vec::new()],
        }
    }
}

impl LayerTree {
    /// The place outside of every layer.
    pub const OUTSIDE: usize = 0;

    /// Finds or adds the layer `name` inside of the layer `outer`.
    pub fn declare(&mut self, outer: usize, name: Option<&LayerName>) -> usize {
        let Some(name) = name else {
            return self.add(outer, None);
        };
        name.0.iter().fold(outer, |outer, part| {
            self.layers[outer]
                .iter()
                .find(|(known, _)| known.as_ref() == Some(part))
                .map(|(_, layer)| *layer)
                .unwrap_or_else(|| self.add(outer, Some(part.clone())))
        })
    }

    fn add(&mut self, outer: usize, name: Option<String>) -> usize {
        let added = self.layers.len();
        self.layers.push(Vec::new());
        self.layers[outer].push((name, added));
        added
    }

    /// The place of every layer in the cascade. The layers inside of another one come before the
    /// rules that stand in it directly.
    pub fn order(&self) -> Vec<CascadeLayer> {
        let mut order = vec![CascadeLayer::Unlayered; self.layers.len()];
        let mut place = 0;
        let mut open = vec![(Self::OUTSIDE, 0)];
        while let Some((layer, next)) = open.pop() {
            if let Some((_, inner)) = self.layers[layer].get(next) {
                open.push((layer, next + 1));
                open.push((*inner, 0));
            } else if layer != Self::OUTSIDE {
                order[layer] = CascadeLayer::Layer(place);
                place += 1;
            }
        }
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(source: &str) -> LayerName {
        LayerName::parse(source).expect(source)
    }

    #[test]
    fn names_are_identifiers_with_dots_between_them() {
        for source in ["a", " a.b ", "A.B-c\\31", "--x.y", "a.\\."] {
            assert!(LayerName::parse(source).is_some(), "{source}");
        }
        for source in [
            "",
            "a.",
            ".a",
            "a .b",
            "a. b",
            "a b",
            "a,b",
            "a.initial",
            "revert-layer",
            "1",
        ] {
            assert!(LayerName::parse(source).is_none(), "{source}");
        }
        let names = LayerName::parse_list("a , b.c,\\.").expect("a list");
        let texts: Vec<_> = names.iter().map(LayerName::to_string).collect();
        assert_eq!(texts, ["a", "b.c", "\\."]);
        assert!(LayerName::parse_list("a, ").is_none());
    }

    #[test]
    fn inner_layers_come_before_the_rules_beside_them() {
        let mut tree = LayerTree::default();
        let a = tree.declare(LayerTree::OUTSIDE, Some(&name("a")));
        let b = tree.declare(LayerTree::OUTSIDE, Some(&name("b")));
        let inner = tree.declare(LayerTree::OUTSIDE, Some(&name("a.x")));
        let deeper = tree.declare(a, Some(&name("x.y")));
        let nameless = [tree.declare(a, None), tree.declare(a, None)];
        assert_eq!(
            tree.declare(LayerTree::OUTSIDE, Some(&name("a.x.y"))),
            deeper
        );
        let order = tree.order();
        assert_eq!(order[LayerTree::OUTSIDE], CascadeLayer::Unlayered);
        let places: Vec<_> = [deeper, inner, nameless[0], nameless[1], a, b]
            .into_iter()
            .map(|layer| order[layer])
            .collect();
        assert_eq!(places, [0, 1, 2, 3, 4, 5].map(CascadeLayer::Layer));
    }
}
