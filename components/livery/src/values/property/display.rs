use super::*;
use crate::values::read::{keyword, named, take, whole};

keyword_value! {
    pub enum DisplayOutside {
        Block => "block",
        Inline => "inline",
        RunIn => "run-in",
    }
}

keyword_value! {
    pub enum DisplayInside {
        Flow => "flow",
        FlowRoot => "flow-root",
        Table => "table",
        Flex => "flex",
        Grid => "grid",
    }
}

keyword_value! {
    pub enum TablePart {
        RowGroup => "table-row-group",
        HeaderGroup => "table-header-group",
        FooterGroup => "table-footer-group",
        Row => "table-row",
        Cell => "table-cell",
        ColumnGroup => "table-column-group",
        Column => "table-column",
        Caption => "table-caption",
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Display {
    None,
    Contents,
    Box {
        outside: DisplayOutside,
        inside: DisplayInside,
        list_item: bool,
    },
    Part(TablePart),
}

impl Display {
    pub const INLINE: Self = Self::plain(DisplayOutside::Inline, DisplayInside::Flow);
    pub const BLOCK: Self = Self::plain(DisplayOutside::Block, DisplayInside::Flow);
    pub const FLOW_ROOT: Self = Self::plain(DisplayOutside::Block, DisplayInside::FlowRoot);
    pub const INLINE_BLOCK: Self = Self::plain(DisplayOutside::Inline, DisplayInside::FlowRoot);
    pub const FLEX: Self = Self::plain(DisplayOutside::Block, DisplayInside::Flex);
    pub const INLINE_FLEX: Self = Self::plain(DisplayOutside::Inline, DisplayInside::Flex);
    pub const GRID: Self = Self::plain(DisplayOutside::Block, DisplayInside::Grid);
    pub const INLINE_GRID: Self = Self::plain(DisplayOutside::Inline, DisplayInside::Grid);
    pub const TABLE: Self = Self::plain(DisplayOutside::Block, DisplayInside::Table);
    pub const INLINE_TABLE: Self = Self::plain(DisplayOutside::Inline, DisplayInside::Table);

    const ONE_WORD: [(&'static str, Self); 6] = [
        ("none", Self::None),
        ("contents", Self::Contents),
        ("inline-block", Self::INLINE_BLOCK),
        ("inline-table", Self::INLINE_TABLE),
        ("inline-flex", Self::INLINE_FLEX),
        ("inline-grid", Self::INLINE_GRID),
    ];

    pub const fn plain(outside: DisplayOutside, inside: DisplayInside) -> Self {
        Self::Box {
            outside,
            inside,
            list_item: false,
        }
    }

    pub const fn outside(self) -> Option<DisplayOutside> {
        match self {
            Self::Box { outside, .. } => Some(outside),
            _ => None,
        }
    }

    pub const fn inside(self) -> Option<DisplayInside> {
        match self {
            Self::Box { inside, .. } => Some(inside),
            _ => None,
        }
    }

    pub const fn part(self) -> Option<TablePart> {
        match self {
            Self::Part(part) => Some(part),
            _ => None,
        }
    }

    pub const fn makes_a_box(self) -> bool {
        !matches!(self, Self::None | Self::Contents)
    }

    pub const fn is_list_item(self) -> bool {
        matches!(
            self,
            Self::Box {
                list_item: true,
                ..
            }
        )
    }

    pub const fn is_inline_level(self) -> bool {
        matches!(
            self.outside(),
            Some(DisplayOutside::Inline | DisplayOutside::RunIn)
        )
    }

    pub const fn is_inline_flow(self) -> bool {
        self.is_inline_level() && matches!(self.inside(), Some(DisplayInside::Flow))
    }

    pub const fn is_atomic_inline(self) -> bool {
        self.is_inline_level() && !self.is_inline_flow()
    }

    pub const fn is_table(self) -> bool {
        matches!(self.inside(), Some(DisplayInside::Table))
    }

    pub const fn is_grid(self) -> bool {
        matches!(self.inside(), Some(DisplayInside::Grid))
    }

    pub const fn is_flex(self) -> bool {
        matches!(self.inside(), Some(DisplayInside::Flex))
    }

    pub const fn holds_items(self) -> bool {
        self.is_flex() || self.is_grid()
    }

    pub const fn blockified(self) -> Self {
        let (inside, list_item) = match self {
            Self::None | Self::Contents => return self,
            Self::Part(_) => return Self::BLOCK,
            Self::Box {
                outside: DisplayOutside::Block,
                ..
            } => return self,
            Self::Box {
                inside: DisplayInside::FlowRoot,
                list_item,
                ..
            } => (DisplayInside::Flow, list_item),
            Self::Box {
                inside, list_item, ..
            } => (inside, list_item),
        };
        Self::Box {
            outside: DisplayOutside::Block,
            inside,
            list_item,
        }
    }
}

impl std::str::FromStr for Display {
    type Err = ParseError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        whole(input, |parser| {
            let single = named(parser, &Self::ONE_WORD)
                .or_else(|| keyword::<TablePart>(parser).map(Self::Part));
            if single.is_some() {
                return single;
            }
            let (mut outside, mut inside, mut list_item) = (None, None, None);
            while take(&mut outside, parser, keyword::<DisplayOutside>)
                || take(&mut inside, parser, keyword::<DisplayInside>)
                || take(&mut list_item, parser, |parser| {
                    named(parser, &[("list-item", ())])
                })
            {}
            let list_item = list_item.is_some();
            let said = outside.is_some() || inside.is_some() || list_item;
            let inside = inside.unwrap_or(DisplayInside::Flow);
            let flows = matches!(inside, DisplayInside::Flow | DisplayInside::FlowRoot);
            (said && (flows || !list_item)).then(|| Self::Box {
                outside: outside.unwrap_or(DisplayOutside::Block),
                inside,
                list_item,
            })
        })
        .ok_or_else(|| ParseError::expected("display"))
    }
}

impl fmt::Display for Display {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some((word, _)) = Self::ONE_WORD.iter().find(|(_, known)| known == self) {
            return formatter.write_str(word);
        }
        let (outside, inside, list_item) = match self {
            Self::Part(part) => return part.fmt(formatter),
            Self::Box {
                outside,
                inside,
                list_item,
            } => (outside, inside, list_item),
            Self::None | Self::Contents => return Ok(()),
        };
        let flows = *inside == DisplayInside::Flow;
        let mut separator = "";
        if *outside != DisplayOutside::Block || (flows && !list_item) {
            outside.fmt(formatter)?;
            separator = " ";
        }
        if !flows {
            formatter.write_str(separator)?;
            inside.fmt(formatter)?;
            separator = " ";
        }
        if *list_item {
            formatter.write_str(separator)?;
            formatter.write_str("list-item")?;
        }
        Ok(())
    }
}
