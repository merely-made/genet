use std::{cell::Cell, fmt};

use cssparser::{Delimiter, Parser, serialize_identifier};

use crate::conditions::{Condition, Feature, Kind, Known, Subject, Word};
use crate::media::{Device, ViewportSizes};
use crate::values::read::attempt;
use crate::values::{
    ContainerAxisSize, ContainerName, ContainerType, FontLengths, MissingLengths,
    RelativeLengthEnvironment, WritingMode,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ContainerAxis {
    Width,
    Height,
    Inline,
    Block,
}

impl Subject for ContainerSnapshot {
    const FEATURES: &'static [Known<Self>] = &[
        Known {
            name: "width",
            kind: Kind::Length(|container| container.size(ContainerAxis::Width)),
        },
        Known {
            name: "height",
            kind: Kind::Length(|container| container.size(ContainerAxis::Height)),
        },
        Known {
            name: "inline-size",
            kind: Kind::Length(|container| container.size(ContainerAxis::Inline)),
        },
        Known {
            name: "block-size",
            kind: Kind::Length(|container| container.size(ContainerAxis::Block)),
        },
        Known {
            name: "aspect-ratio",
            kind: Kind::Ratio(|container| (container.width, container.height)),
        },
        Known {
            name: "orientation",
            kind: Kind::Words(&[
                Word::new("portrait", |container| container.height >= container.width),
                Word::new("landscape", |container| container.height < container.width),
            ]),
        },
    ];
}

fn feature_axes(feature: &Feature<ContainerSnapshot>) -> u8 {
    match feature.name() {
        "width" => axis_bit(ContainerAxis::Width),
        "height" => axis_bit(ContainerAxis::Height),
        "inline-size" => axis_bit(ContainerAxis::Inline),
        "block-size" => axis_bit(ContainerAxis::Block),
        _ => axis_bit(ContainerAxis::Width) | axis_bit(ContainerAxis::Height),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContainerCondition {
    name: Option<String>,
    query: Option<Condition<ContainerSnapshot>>,
}

impl ContainerCondition {
    fn read(input: &mut Parser<'_>) -> Result<Self, cssparser::ParseError<()>> {
        let name = attempt(input, ContainerName::read_name);
        let query = if name.is_some() && input.is_exhausted() {
            None
        } else {
            Some(Condition::read(input)?)
        };
        Ok(Self { name, query })
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The name as it stands in a style sheet, empty without one.
    pub fn name_text(&self) -> String {
        let mut text = String::new();
        if let Some(name) = &self.name {
            let _ = serialize_identifier(name, &mut text);
        }
        text
    }

    pub fn query_text(&self) -> String {
        self.query
            .as_ref()
            .map_or_else(String::new, ToString::to_string)
    }

    fn matches(&self, containers: &[ContainerSnapshot], device: &Device) -> bool {
        let axes = match &self.query {
            Some(query) if !query.is_known() => return false,
            Some(query) => query
                .features()
                .into_iter()
                .fold(0, |axes, feature| axes | feature_axes(feature)),
            None => 0,
        };
        let queried = containers.iter().position(|container| {
            self.name
                .as_ref()
                .is_none_or(|name| container.names.contains(name))
                && (axes == 0 || container.supports(axes))
        });
        let Some(index) = queried else {
            return false;
        };
        let container = &containers[index];
        let environment = RelativeLengthEnvironment::viewport(device.viewport_sizes)
            .with_containers(&containers[index + 1..])
            .with_vertical_writing(container.writing_mode.is_vertical())
            .with_font(container.font.assumed())
            .with_root_font(container.root_font.assumed());
        self.query
            .as_ref()
            .is_none_or(|query| query.holds(container, environment) == Some(true))
    }
}

impl fmt::Display for ContainerCondition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(name) = &self.name {
            serialize_identifier(name, formatter)?;
        }
        if let Some(query) = &self.query {
            let separator = if self.name.is_some() { " " } else { "" };
            write!(formatter, "{separator}{query}")?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContainerQuery {
    conditions: Vec<ContainerCondition>,
}

impl ContainerQuery {
    pub(super) fn parse(source: &str) -> Option<Self> {
        let mut input = Parser::new(source);
        let mut conditions = Vec::new();
        loop {
            let condition = input
                .parse_until_before(Delimiter::Comma, ContainerCondition::read)
                .ok()?;
            conditions.push(condition);
            if input.expect_comma().is_err() {
                return Some(Self { conditions });
            }
        }
    }

    pub fn conditions(&self) -> &[ContainerCondition] {
        &self.conditions
    }

    pub fn relative_lengths(&self) -> MissingLengths {
        let missing = Cell::new(MissingLengths::default());
        let environment =
            RelativeLengthEnvironment::viewport(ViewportSizes::uniform(0.0, 0.0)).noting(&missing);
        self.conditions
            .iter()
            .filter_map(|condition| condition.query.as_ref())
            .flat_map(Condition::features)
            .for_each(|feature| feature.measure(environment));
        missing.get()
    }

    pub fn matches(&self, containers: &[ContainerSnapshot], device: &Device) -> bool {
        self.conditions
            .iter()
            .any(|condition| condition.matches(containers, device))
    }
}

impl fmt::Display for ContainerQuery {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, condition) in self.conditions.iter().enumerate() {
            if index > 0 {
                formatter.write_str(", ")?;
            }
            condition.fmt(formatter)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContainerSnapshot {
    pub names: Vec<String>,
    pub container_type: ContainerType,
    pub writing_mode: WritingMode,
    pub width: f32,
    pub height: f32,
    pub font: FontLengths,
    pub root_font: FontLengths,
}

impl RelativeLengthEnvironment<'_> {
    pub fn with_containers(mut self, nearest_first: &[ContainerSnapshot]) -> Self {
        let size = |axis: ContainerAxis| {
            nearest_first
                .iter()
                .find(|container| container.supports(axis_bit(axis)))
                .map_or(ContainerAxisSize::Fallback, |container| {
                    ContainerAxisSize::Size(container.size(axis))
                })
        };
        self.container_width = size(ContainerAxis::Width);
        self.container_height = size(ContainerAxis::Height);
        self
    }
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

    fn size(&self, axis: ContainerAxis) -> f32 {
        let vertical = self.writing_mode.is_vertical();
        match axis {
            ContainerAxis::Width => self.width,
            ContainerAxis::Height => self.height,
            ContainerAxis::Inline if vertical => self.height,
            ContainerAxis::Inline => self.width,
            ContainerAxis::Block if vertical => self.width,
            ContainerAxis::Block => self.height,
        }
    }
}

const fn axis_bit(axis: ContainerAxis) -> u8 {
    1 << axis as u8
}
