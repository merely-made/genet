use crate::media::Device;
use crate::values::{
    ContainerType, LengthPercentage, RelativeLengthEnvironment, WritingMode,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ContainerAxis {
    Width,
    Height,
    Inline,
    Block,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ContainerComparison {
    Less,
    LessEqual,
    Equal,
    GreaterEqual,
    Greater,
}

#[derive(Clone, Debug, PartialEq)]
struct ContainerFeature {
    axis: ContainerAxis,
    comparison: ContainerComparison,
    value: LengthPercentage,
}

#[derive(Clone, Debug, PartialEq)]
enum ContainerCondition {
    Feature(ContainerFeature),
    Not(Box<ContainerCondition>),
    And(Vec<ContainerCondition>),
    Or(Vec<ContainerCondition>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContainerQuery {
    name: Option<String>,
    condition: ContainerCondition,
    css_text: String,
}

impl ContainerQuery {
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    pub fn css_text(&self) -> &str {
        &self.css_text
    }

    pub fn matches(&self, containers: &[ContainerSnapshot], device: &Device) -> bool {
        let required = required_container_axes(&self.condition);
        let Some(container) = containers.iter().find(|container| {
            self.name
                .as_ref()
                .is_none_or(|name| container.names.iter().any(|candidate| candidate == name))
                && container.supports(required)
        }) else {
            return false;
        };
        self.condition.matches(container, device)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContainerSnapshot {
    pub names: Vec<String>,
    pub container_type: ContainerType,
    pub writing_mode: WritingMode,
    pub width: f32,
    pub height: f32,
    pub inline_size: f32,
    pub block_size: f32,
}

impl ContainerSnapshot {
    fn supports(&self, axes: u8) -> bool {
        if self.container_type == ContainerType::Size {
            return true;
        }
        if self.container_type != ContainerType::InlineSize {
            return false;
        }
        let inline_physical = if self.writing_mode.is_vertical() {
            axis_bit(ContainerAxis::Height)
        } else {
            axis_bit(ContainerAxis::Width)
        };
        let supported = axis_bit(ContainerAxis::Inline) | inline_physical;
        axes & !supported == 0
    }
}

const fn axis_bit(axis: ContainerAxis) -> u8 {
    1 << axis as u8
}

fn required_container_axes(condition: &ContainerCondition) -> u8 {
    match condition {
        ContainerCondition::Feature(feature) => axis_bit(feature.axis),
        ContainerCondition::Not(condition) => required_container_axes(condition),
        ContainerCondition::And(conditions) | ContainerCondition::Or(conditions) => {
            conditions.iter().fold(0, |axes, condition| {
                axes | required_container_axes(condition)
            })
        },
    }
}

impl ContainerCondition {
    fn matches(&self, container: &ContainerSnapshot, device: &Device) -> bool {
        match self {
            Self::Feature(feature) => feature.matches(container, device),
            Self::Not(condition) => !condition.matches(container, device),
            Self::And(conditions) => conditions
                .iter()
                .all(|condition| condition.matches(container, device)),
            Self::Or(conditions) => conditions
                .iter()
                .any(|condition| condition.matches(container, device)),
        }
    }
}

impl ContainerFeature {
    fn matches(&self, container: &ContainerSnapshot, device: &Device) -> bool {
        let actual = match self.axis {
            ContainerAxis::Width => container.width,
            ContainerAxis::Height => container.height,
            ContainerAxis::Inline => container.inline_size,
            ContainerAxis::Block => container.block_size,
        };
        let expected = self
            .value
            .resolve_relative(RelativeLengthEnvironment::viewport(device.viewport_sizes))
            .resolve_font_relative(16.0, 16.0)
            .to_px(16.0, 16.0, 0.0);
        match self.comparison {
            ContainerComparison::Less => actual < expected,
            ContainerComparison::LessEqual => actual <= expected,
            ContainerComparison::Equal => (actual - expected).abs() < 0.001,
            ContainerComparison::GreaterEqual => actual >= expected,
            ContainerComparison::Greater => actual > expected,
        }
    }
}
pub(super) fn parse_container_query(source: &str) -> Result<ContainerQuery, String> {
    let source = source.trim();
    if source.is_empty() {
        return Err("empty container query".to_owned());
    }
    let (name, condition) = if source.starts_with('(')
        || source
            .get(..3)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("not"))
    {
        (None, source)
    } else {
        let Some(split) = source.find(char::is_whitespace) else {
            return Err("container query needs a condition".to_owned());
        };
        let name = source[..split].trim();
        let parsed = name
            .parse::<crate::values::ContainerName>()
            .map_err(|error| error.to_string())?;
        if !matches!(parsed, crate::values::ContainerName::Names(ref names) if names.len() == 1) {
            return Err("container query name must be one custom identifier".to_owned());
        }
        (Some(name.to_owned()), source[split..].trim())
    };
    Ok(ContainerQuery {
        name,
        condition: parse_container_condition(condition)?,
        css_text: source.to_owned(),
    })
}

fn parse_container_condition(source: &str) -> Result<ContainerCondition, String> {
    let source = source.trim();
    let parts = split_top_level_keyword(source, "or");
    if parts.len() > 1 {
        return parts
            .into_iter()
            .map(parse_container_condition)
            .collect::<Result<Vec<_>, _>>()
            .map(ContainerCondition::Or);
    }
    let parts = split_top_level_keyword(source, "and");
    if parts.len() > 1 {
        return parts
            .into_iter()
            .map(parse_container_condition)
            .collect::<Result<Vec<_>, _>>()
            .map(ContainerCondition::And);
    }
    if source
        .get(..3)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("not"))
        && source[3..].chars().next().is_some_and(char::is_whitespace)
    {
        return Ok(ContainerCondition::Not(Box::new(
            parse_container_condition(source[3..].trim())?,
        )));
    }
    let source = strip_outer_parentheses(source).unwrap_or(source);
    let nested_or = split_top_level_keyword(source, "or");
    let nested_and = split_top_level_keyword(source, "and");
    if nested_or.len() > 1 || nested_and.len() > 1 {
        return parse_container_condition(source);
    }
    parse_container_feature(source)
}

fn split_top_level_keyword<'a>(source: &'a str, keyword: &str) -> Vec<&'a str> {
    let mut depth = 0_i32;
    let mut start = 0;
    let mut parts = Vec::new();
    let bytes = source.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ => {},
        }
        if depth == 0
            && index > 0
            && bytes[index - 1].is_ascii_whitespace()
            && source[index..]
                .get(..keyword.len())
                .is_some_and(|candidate| candidate.eq_ignore_ascii_case(keyword))
            && bytes
                .get(index + keyword.len())
                .is_some_and(u8::is_ascii_whitespace)
        {
            parts.push(source[start..index].trim());
            index += keyword.len();
            start = index;
            continue;
        }
        index += 1;
    }
    if parts.is_empty() {
        vec![source]
    } else {
        parts.push(source[start..].trim());
        parts
    }
}

fn strip_outer_parentheses(source: &str) -> Option<&str> {
    if !source.starts_with('(') || !source.ends_with(')') {
        return None;
    }
    let mut depth = 0_i32;
    for (index, character) in source.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 && index + 1 != source.len() {
                    return None;
                }
            },
            _ => {},
        }
        if depth < 0 {
            return None;
        }
    }
    (depth == 0).then(|| source[1..source.len() - 1].trim())
}

fn parse_container_feature(source: &str) -> Result<ContainerCondition, String> {
    let source = source.trim();
    let tokens = source.split_ascii_whitespace().collect::<Vec<_>>();
    if tokens.len() == 5 {
        let first_value = parse_query_length(tokens[0])?;
        let first_comparison = parse_comparison_token(tokens[1])?;
        let axis = parse_container_axis(tokens[2])?;
        let second_comparison = parse_comparison_token(tokens[3])?;
        let second_value = parse_query_length(tokens[4])?;
        return Ok(ContainerCondition::And(vec![
            ContainerCondition::Feature(ContainerFeature {
                axis,
                comparison: invert_comparison(first_comparison),
                value: first_value,
            }),
            ContainerCondition::Feature(ContainerFeature {
                axis,
                comparison: second_comparison,
                value: second_value,
            }),
        ]));
    }
    if let Some((name, value)) = source.split_once(':') {
        let name = name.trim().to_ascii_lowercase();
        let (comparison, axis_name) = if let Some(axis) = name.strip_prefix("min-") {
            (ContainerComparison::GreaterEqual, axis)
        } else if let Some(axis) = name.strip_prefix("max-") {
            (ContainerComparison::LessEqual, axis)
        } else {
            (ContainerComparison::Equal, name.as_str())
        };
        return Ok(ContainerCondition::Feature(ContainerFeature {
            axis: parse_container_axis(axis_name)?,
            comparison,
            value: parse_query_length(value)?,
        }));
    }
    for token in [">=", "<=", ">", "<", "="] {
        if let Some((left, right)) = split_top_level_operator(source, token) {
            let comparison = parse_comparison_token(token)?;
            if let Ok(axis) = parse_container_axis(left.trim()) {
                return Ok(ContainerCondition::Feature(ContainerFeature {
                    axis,
                    comparison,
                    value: parse_query_length(right)?,
                }));
            }
            return Ok(ContainerCondition::Feature(ContainerFeature {
                axis: parse_container_axis(right.trim())?,
                comparison: invert_comparison(comparison),
                value: parse_query_length(left)?,
            }));
        }
    }
    Err("unsupported container size feature".to_owned())
}

fn split_top_level_operator<'a>(source: &'a str, operator: &str) -> Option<(&'a str, &'a str)> {
    let mut depth = 0_i32;
    for (index, character) in source.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth == 0 && source[index..].starts_with(operator) => {
                return Some((&source[..index], &source[index + operator.len()..]));
            },
            _ => {},
        }
    }
    None
}

fn parse_container_axis(source: &str) -> Result<ContainerAxis, String> {
    match source.trim().to_ascii_lowercase().as_str() {
        "width" => Ok(ContainerAxis::Width),
        "height" => Ok(ContainerAxis::Height),
        "inline-size" => Ok(ContainerAxis::Inline),
        "block-size" => Ok(ContainerAxis::Block),
        _ => Err("unsupported container axis".to_owned()),
    }
}

fn parse_comparison_token(source: &str) -> Result<ContainerComparison, String> {
    match source.trim() {
        "<" => Ok(ContainerComparison::Less),
        "<=" => Ok(ContainerComparison::LessEqual),
        "=" => Ok(ContainerComparison::Equal),
        ">=" => Ok(ContainerComparison::GreaterEqual),
        ">" => Ok(ContainerComparison::Greater),
        _ => Err("invalid container comparison".to_owned()),
    }
}

const fn invert_comparison(comparison: ContainerComparison) -> ContainerComparison {
    match comparison {
        ContainerComparison::Less => ContainerComparison::Greater,
        ContainerComparison::LessEqual => ContainerComparison::GreaterEqual,
        ContainerComparison::Equal => ContainerComparison::Equal,
        ContainerComparison::GreaterEqual => ContainerComparison::LessEqual,
        ContainerComparison::Greater => ContainerComparison::Less,
    }
}

fn parse_query_length(source: &str) -> Result<LengthPercentage, String> {
    let value = source
        .trim()
        .parse::<LengthPercentage>()
        .map_err(|error| error.to_string())?;
    if value.has_percentage() {
        return Err("container query size cannot be a percentage".to_owned());
    }
    Ok(value)
}
