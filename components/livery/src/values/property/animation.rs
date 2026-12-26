use super::*;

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
