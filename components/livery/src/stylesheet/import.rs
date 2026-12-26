use std::fmt;

use cssparser::{ParseError, Parser, Token, serialize_string};

use super::cssom::{CssomRule, CssomRuleKind};
use super::parse::{Context, RuleParser};
use super::{CssRule, LayerName, request_options};
use crate::at_rule::AtRuleName;
use crate::cascade::Origin;
use crate::css_comments::without_comments;
use crate::css_source::{BlockItem, BlockScope, block_items};
use crate::media::MediaQueryList;
use crate::supports::SupportsCondition;
use crate::values::read::{attempt, whole};

/// `@import` with all that it says about the sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportRule {
    url: String,
    request_options: String,
    layer: Option<ImportLayer>,
    supports: Option<(String, bool)>,
    pub(super) media: MediaQueryList,
    pub(super) number: Option<usize>,
}

/// The cascade layer that takes an imported sheet.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ImportLayer {
    Nameless,
    Named(LayerName),
}

impl ImportLayer {
    pub fn name(&self) -> Option<&LayerName> {
        match self {
            Self::Nameless => None,
            Self::Named(name) => Some(name),
        }
    }
}

impl ImportRule {
    /// Reads what follows the keyword.
    pub(super) fn parse(source: &str) -> Option<Self> {
        whole(source, |input| {
            let (url, request_options) = read_address(input)?;
            Some(Self {
                url,
                request_options,
                layer: attempt(input, read_layer),
                supports: attempt(input, read_supports),
                media: MediaQueryList::parse(rest(input)?),
                number: None,
            })
        })
    }

    /// The address as it is written.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// `cross-origin()`, `integrity()` and `referrer-policy()` as written beside the address.
    pub fn request_options(&self) -> &str {
        &self.request_options
    }

    pub fn layer(&self) -> Option<&ImportLayer> {
        self.layer.as_ref()
    }

    /// What `supports()` asks for.
    pub fn supports_text(&self) -> Option<&str> {
        self.supports.as_ref().map(|(text, _)| text.as_str())
    }

    /// Whether everything that `supports()` asks for is there. Otherwise the rule does nothing.
    pub fn is_supported(&self) -> bool {
        self.supports.as_ref().is_none_or(|(_, holds)| *holds)
    }

    pub fn media(&self) -> &MediaQueryList {
        &self.media
    }

    /// Its place among the imports of the text that the sheet was read from. A rule that was
    /// inserted later has none.
    pub fn number(&self) -> Option<usize> {
        self.number
    }

    pub(super) fn cssom_rule(&self) -> CssomRule {
        CssomRule {
            condition_text: Some(self.media.to_string()),
            ..CssomRule::new(CssomRuleKind::Import, self.to_string(), Vec::new())
        }
    }
}

fn read_address(input: &mut Parser<'_>) -> Option<(String, String)> {
    match input.next().ok()? {
        Token::QuotedString(url) | Token::UnquotedUrl(url) => {
            Some((url.to_string(), String::new()))
        },
        Token::Function(name) if name.eq_ignore_ascii_case("url") => within(input, |input| {
            let url = input.expect_string().ok()?.to_string();
            Some((url, request_options::read(input)?))
        }),
        _ => None,
    }
}

fn read_layer(input: &mut Parser<'_>) -> Option<ImportLayer> {
    match input.next().ok()? {
        Token::Ident(name) if name.eq_ignore_ascii_case("layer") => Some(ImportLayer::Nameless),
        Token::Function(name) if name.eq_ignore_ascii_case("layer") => {
            within(input, LayerName::read).map(ImportLayer::Named)
        },
        _ => None,
    }
}

fn read_supports(input: &mut Parser<'_>) -> Option<(String, bool)> {
    input.expect_function_matching("supports").ok()?;
    let text = within(input, |input| rest(input).map(str::to_owned))?;
    let condition = text.parse::<SupportsCondition>().ok().or_else(|| {
        is_declaration(&text)
            .then(|| format!("({text})").parse().ok())
            .flatten()
    })?;
    Some((text, condition.holds()))
}

fn is_declaration(source: &str) -> bool {
    let mut input = Parser::new(source);
    input.expect_ident().is_ok() && input.expect_colon().is_ok()
}

fn within<T>(input: &mut Parser<'_>, read: impl FnOnce(&mut Parser<'_>) -> Option<T>) -> Option<T> {
    let result: Result<T, ParseError<()>> =
        input.parse_nested_block(|input| read(input).ok_or_else(|| ParseError::custom(())));
    result.ok()
}

fn rest<'i>(input: &mut Parser<'i>) -> Option<&'i str> {
    input.skip_whitespace();
    let start = input.position();
    input.expect_no_error_token().ok()?;
    Some(input.slice_from(start).trim())
}

impl fmt::Display for ImportRule {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("@import url(")?;
        serialize_string(&self.url, formatter)?;
        if !self.request_options.is_empty() {
            write!(formatter, " {}", self.request_options)?;
        }
        formatter.write_str(")")?;
        match &self.layer {
            None => {},
            Some(ImportLayer::Nameless) => formatter.write_str(" layer")?,
            Some(ImportLayer::Named(name)) => write!(formatter, " layer({name})")?,
        }
        if let Some((text, _)) = &self.supports {
            write!(formatter, " supports({text})")?;
        }
        if !self.media.queries().is_empty() {
            write!(formatter, " {}", self.media)?;
        }
        formatter.write_str(";")
    }
}

/// The imports that a sheet begins with, and whether one stands too late to count. Nothing
/// behind the first other rule is read.
pub fn leading_imports(source: &str) -> (Vec<ImportRule>, bool) {
    let clean = without_comments(source);
    let mut parser = RuleParser::new(Origin::Author);
    let mut imports = Vec::new();
    let mut items = block_items(&clean, BlockScope::Sheet).into_iter();
    while parser.head.admits_imports() {
        let Some(item) = items.next() else {
            return (imports, false);
        };
        let item = match item {
            BlockItem::Rule { prelude, .. } => BlockItem::Rule { prelude, body: "" },
            item => item,
        };
        if let Some(CssRule::Import(import)) = parser.rule(item, Context::SHEET) {
            imports.push(import);
        }
    }
    let is_import = |item: BlockItem<'_>| match item {
        BlockItem::Statement(source) => AtRuleName::split(source).0 == Some(AtRuleName::Import),
        _ => false,
    };
    (imports, items.any(is_import))
}
