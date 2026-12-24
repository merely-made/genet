use super::*;

keyword_value! {
    pub enum AnimationPlayState {
        Running => "running",
        Paused => "paused",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AnimationName {
    None,
    Name(Box<str>),
}

impl AnimationName {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::None => None,
            Self::Name(name) => Some(name),
        }
    }
}

impl FromStr for AnimationName {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let input = input.trim();
        if input.eq_ignore_ascii_case("none") {
            return Ok(Self::None);
        }
        let valid = !input.is_empty()
            && input.chars().enumerate().all(|(index, ch)| {
                ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-') && index > 0
            })
            && input
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_alphabetic() || matches!(ch, '_' | '-'));
        if valid {
            Ok(Self::Name(input.into()))
        } else {
            Err(ParseError::expected("none or a custom animation name"))
        }
    }
}

impl fmt::Display for AnimationName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::Name(name) => formatter.write_str(name),
        }
    }
}

keyword_value! {
    pub enum BorderStyle {
        None => "none",
        Hidden => "hidden",
        Dotted => "dotted",
        Dashed => "dashed",
        Solid => "solid",
        Double => "double",
        Groove => "groove",
        Ridge => "ridge",
        Inset => "inset",
        Outset => "outset",
    }
}

keyword_value! {
    pub enum Display {
        None => "none",
        Contents => "contents",
        Inline => "inline",
        Block => "block",
        FlowRoot => "flow-root",
        ListItem => "list-item",
        InlineBlock => "inline-block",
        Flex => "flex",
        Grid => "grid",
        InlineGrid => "inline-grid",
        Table => "table",
        InlineTable => "inline-table",
        TableRowGroup => "table-row-group",
        TableHeaderGroup => "table-header-group",
        TableFooterGroup => "table-footer-group",
        TableRow => "table-row",
        TableCell => "table-cell",
        TableColumnGroup => "table-column-group",
        TableColumn => "table-column",
        TableCaption => "table-caption",
    }
}

keyword_value! {
    pub enum Float {
        None => "none",
        Left => "left",
        Right => "right",
    }
}

keyword_value! {
    pub enum ShapeOutside {
        None => "none",
        MarginBox => "margin-box",
        BorderBox => "border-box",
        PaddingBox => "padding-box",
        ContentBox => "content-box",
    }
}

keyword_value! {
    pub enum BoxSizing {
        ContentBox => "content-box",
        BorderBox => "border-box",
    }
}

keyword_value! {
    pub enum Clear {
        None => "none",
        Left => "left",
        Right => "right",
        Both => "both",
    }
}

keyword_value! {
    pub enum TableLayout {
        Auto => "auto",
        Fixed => "fixed",
    }
}

keyword_value! {
    pub enum BorderCollapse {
        Separate => "separate",
        Collapse => "collapse",
    }
}

keyword_value! {
    pub enum CaptionSide {
        Top => "top",
        Bottom => "bottom",
    }
}

keyword_value! {
    pub enum EmptyCells {
        Show => "show",
        Hide => "hide",
    }
}

keyword_value! {
    pub enum ContainerType {
        Normal => "normal",
        Size => "size",
        InlineSize => "inline-size",
    }
}
