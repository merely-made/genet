use layout_dom_api::{LayoutDom, NodeKind, flat_parent};
use livery::{
    ComputedValues,
    values::{Display, Float, Hyphens, Position, Visibility, WhiteSpaceCollapse},
};
use std::hash::Hash;

use super::{is_css_whitespace, transform_text};
use crate::{shown_children::shown_children, style::StylePlane};

const XHTML: &str = "http://www.w3.org/1999/xhtml";
const SVG: &str = "http://www.w3.org/2000/svg";
const REPLACED: [&str; 11] = [
    "audio", "canvas", "embed", "iframe", "img", "input", "meter", "object", "progress",
    "textarea", "video",
];

pub fn rendered_text<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    element: D::NodeId,
) -> Option<String>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if !is_shown(dom, styles, element) {
        return None;
    }
    let mut block = element;
    while matches!(
        Shape::of(dom, styles, block),
        Shape::Inline | Shape::Contents
    ) {
        let Some(parent) = dom.parent(block).filter(|&id| styles.get(id).is_some()) else {
            break;
        };
        block = parent;
    }
    let mut reader = Reader {
        dom,
        styles,
        wanted: element,
        progress: Progress::Before,
        pieces: Vec::new(),
        space: None,
        at_start: true,
        is_drawing: false,
        around: Vec::new(),
    };
    reader.inside(block, styles.get(block)?);
    Some(joined(reader.pieces))
}

fn is_shown<D>(dom: &D, styles: &StylePlane<D::NodeId>, element: D::NodeId) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let mut at = element;
    let mut is_choice = false;
    loop {
        if styles
            .get(at)
            .is_none_or(|style| style.display == Display::None)
        {
            return false;
        }
        is_choice |= is_one_of(dom, at, XHTML, &["option", "optgroup"]);
        let Some(parent) = flat_parent(dom, at) else {
            return false;
        };
        if dom.kind(parent) == NodeKind::Document {
            return true;
        }
        let is_left_out = is_one_of(dom, parent, XHTML, &REPLACED)
            || (is_one_of(dom, parent, XHTML, &["select"]) && !is_choice)
            || (is_in(dom, parent, SVG)
                && !is_in(dom, at, SVG)
                && !is_one_of(dom, parent, SVG, &["foreignObject"]));
        if is_left_out {
            return false;
        }
        at = parent;
    }
}

fn is_in<D: LayoutDom>(dom: &D, node: D::NodeId, namespace: &str) -> bool {
    dom.element_name(node)
        .is_some_and(|name| name.ns.as_str() == namespace)
}

fn is_one_of<D: LayoutDom>(dom: &D, node: D::NodeId, namespace: &str, names: &[&str]) -> bool {
    dom.element_name(node)
        .is_some_and(|name| name.ns.as_str() == namespace && names.contains(&name.local.as_str()))
}

fn transformed(text: &str, style: &ComputedValues) -> String {
    if style.hyphens != Hyphens::None || !text.contains('\u{ad}') {
        return transform_text(text, style);
    }
    let mut style = style.clone();
    style.hyphens = Hyphens::Manual;
    transform_text(text, &style)
}

enum Piece {
    Text(String),
    Lines(usize),
}

fn joined(pieces: Vec<Piece>) -> String {
    let mut text = String::new();
    let mut lines = 0;
    for piece in pieces {
        match piece {
            Piece::Lines(count) => lines = lines.max(count),
            Piece::Text(more) if more.is_empty() => {},
            Piece::Text(more) => {
                if !text.is_empty() {
                    text.extend(std::iter::repeat_n('\n', lines));
                }
                lines = 0;
                text.push_str(&more);
            },
        }
    }
    text
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Shape {
    Hidden,
    Contents,
    Inline,
    Atom,
    Block,
    Table,
    Rows,
    Row,
    Cell,
}

impl Shape {
    fn of<D>(dom: &D, styles: &StylePlane<D::NodeId>, node: D::NodeId) -> Self
    where
        D: LayoutDom,
        D::NodeId: Copy + Eq + Hash,
    {
        let Some(style) = styles.get(node) else {
            return Self::Hidden;
        };
        let shape = match style.display {
            Display::None | Display::TableColumn | Display::TableColumnGroup => {
                return Self::Hidden;
            },
            Display::Contents => return Self::Contents,
            _ if is_one_of(dom, node, XHTML, &["option", "optgroup"]) => Self::Block,
            Display::Inline
                if is_one_of(dom, node, XHTML, &REPLACED)
                    || is_one_of(dom, node, XHTML, &["select"])
                    || is_one_of(dom, node, SVG, &["svg"]) =>
            {
                Self::Atom
            },
            Display::Inline => Self::Inline,
            Display::InlineBlock | Display::InlineGrid | Display::InlineTable => Self::Atom,
            Display::TableRowGroup | Display::TableHeaderGroup | Display::TableFooterGroup => {
                Self::Rows
            },
            Display::TableRow => Self::Row,
            Display::TableCell => Self::Cell,
            Display::Table => Self::Table,
            _ => Self::Block,
        };
        let is_taken_out = style.float != Float::None
            || matches!(style.position, Position::Absolute | Position::Fixed);
        let is_item = || {
            std::iter::successors(flat_parent(dom, node), |&id| flat_parent(dom, id))
                .map_while(|id| styles.get(id))
                .find(|style| style.display != Display::Contents)
                .is_some_and(arranges_items)
        };
        if shape == Self::Block || shape == Self::Table || !(is_taken_out || is_item()) {
            return shape;
        }
        if style.display == Display::InlineTable {
            Self::Table
        } else {
            Self::Block
        }
    }
}

fn arranges_items(style: &ComputedValues) -> bool {
    matches!(
        style.display,
        Display::Flex | Display::Grid | Display::InlineGrid
    )
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Progress {
    Before,
    Within,
    After,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Holds {
    Anything,
    Rows,
    Cells,
}

struct Around {
    holds: Holds,
    after_row: Option<usize>,
    after_cell: Option<usize>,
}

struct Reader<'a, D: LayoutDom> {
    dom: &'a D,
    styles: &'a StylePlane<D::NodeId>,
    wanted: D::NodeId,
    progress: Progress,
    pieces: Vec<Piece>,
    space: Option<bool>,
    at_start: bool,
    is_drawing: bool,
    around: Vec<Around>,
}

impl<D> Reader<'_, D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    fn is_wanted(&self, style: &ComputedValues) -> bool {
        self.progress == Progress::Within && style.visibility == Visibility::Visible
    }

    fn push(&mut self, text: &str) {
        match self.pieces.last_mut() {
            Some(Piece::Text(last)) if !last.is_empty() => last.push_str(text),
            _ if text.is_empty() => {},
            _ => self.pieces.push(Piece::Text(text.to_owned())),
        }
    }

    fn show_space(&mut self) {
        if self.space.take() == Some(true) {
            self.push(" ");
        }
    }

    fn start_line(&mut self) {
        self.space = None;
        self.at_start = true;
    }

    fn fill(&mut self, place: Option<usize>, text: &str) -> bool {
        if let Some(place) = place {
            self.pieces[place] = Piece::Text(text.to_owned());
        }
        place.is_some()
    }

    fn keep_place(&mut self) -> Option<usize> {
        self.pieces.push(Piece::Text(String::new()));
        Some(self.pieces.len() - 1)
    }

    fn holds(&self) -> Holds {
        self.around
            .last()
            .map_or(Holds::Anything, |box_| box_.holds)
    }

    fn begin_other(&mut self) {
        let Some(around) = self.around.last_mut() else {
            return;
        };
        let (row, cell) = (around.after_row, around.after_cell.take());
        match around.holds {
            Holds::Anything => around.after_row = None,
            Holds::Rows if cell.is_none() => {
                around.after_row = None;
                self.fill(row, "\n");
            },
            Holds::Rows | Holds::Cells => {
                self.fill(cell, "\t");
            },
        }
    }

    fn begin_row(&mut self) {
        let Some(around) = self.around.last_mut() else {
            return;
        };
        around.after_cell = None;
        let row = around.after_row.take();
        self.fill(row, "\n");
    }

    fn begin_cell(&mut self) {
        let Some(around) = self.around.last_mut() else {
            return;
        };
        let (row, cell) = (around.after_row.take(), around.after_cell.take());
        self.fill(row, "\n");
        self.fill(cell, "\t");
    }

    fn inside(&mut self, node: D::NodeId, style: &ComputedValues) {
        let holds = match style.display {
            Display::Table
            | Display::InlineTable
            | Display::TableRowGroup
            | Display::TableHeaderGroup
            | Display::TableFooterGroup => Holds::Rows,
            Display::TableRow => Holds::Cells,
            _ => Holds::Anything,
        };
        self.around.push(Around {
            holds,
            after_row: None,
            after_cell: None,
        });
        self.children(node, style, style);
        self.around.pop();
    }

    fn children(&mut self, node: D::NodeId, style: &ComputedValues, block: &ComputedValues) {
        let is_wanted = node == self.wanted;
        if is_wanted {
            self.progress = Progress::Within;
        }
        let dom = self.dom;
        if is_one_of(dom, node, XHTML, &["select"]) {
            self.choices(node, true);
        } else if is_one_of(dom, node, XHTML, &["optgroup"]) {
            self.choices(node, false);
        } else if !is_one_of(dom, node, XHTML, &REPLACED) && !is_one_of(dom, node, XHTML, &["br"]) {
            let has_shadow = dom.has_shadow_trees() && dom.shadow_root(node).is_some();
            for child in shown_children(dom, node, dom.dom_children(node)) {
                if self.progress == Progress::After && self.space.is_none() {
                    return;
                }
                if has_shadow && dom.assigned_slot(child).is_none() {
                    continue;
                }
                match dom.kind(child) {
                    NodeKind::Element => self.element(child, block),
                    kind if kind.is_text() => self.text(child, style, block),
                    _ => {},
                }
            }
        }
        if is_wanted {
            self.progress = Progress::After;
        }
    }

    fn choices(&mut self, node: D::NodeId, has_groups: bool) {
        let dom = self.dom;
        for child in dom.dom_children(node) {
            if dom.kind(child) != NodeKind::Element
                || Shape::of(dom, self.styles, child) == Shape::Hidden
            {
                continue;
            }
            let is_choice = is_one_of(dom, child, XHTML, &["option"])
                || (has_groups && is_one_of(dom, child, XHTML, &["optgroup"]));
            match self.styles.get(node) {
                Some(style) if is_choice => self.element(child, style),
                _ => self.choices(child, has_groups),
            }
        }
    }

    fn element(&mut self, node: D::NodeId, block: &ComputedValues) {
        let styles = self.styles;
        let Some(style) = styles.get(node) else {
            return;
        };
        let is_drawing = self.is_drawing;
        if is_in(self.dom, node, SVG) {
            self.is_drawing = !is_one_of(self.dom, node, SVG, &["text", "foreignObject"])
                && (is_drawing || is_one_of(self.dom, node, SVG, &["svg"]));
        }
        let shape = Shape::of(self.dom, styles, node);
        let is_break = is_one_of(self.dom, node, XHTML, &["br"]);
        match shape {
            Shape::Hidden => {},
            Shape::Contents => self.children(node, style, block),
            _ if is_break => {
                self.begin_other();
                self.start_line();
                if self.is_wanted(style) {
                    self.push("\n");
                }
            },
            _ => self.shaped(node, shape, style, block),
        }
        self.is_drawing = is_drawing;
    }

    fn shaped(
        &mut self,
        node: D::NodeId,
        shape: Shape,
        style: &ComputedValues,
        block: &ComputedValues,
    ) {
        let lines = match shape {
            _ if is_one_of(self.dom, node, XHTML, &["p"]) => 2,
            Shape::Block | Shape::Table => 1,
            _ => 0,
        };
        let is_wanted = self.is_wanted(style);
        match shape {
            Shape::Row => self.begin_row(),
            Shape::Cell => self.begin_cell(),
            Shape::Rows => {
                if let Some(around) = self.around.last_mut() {
                    around.after_cell = None;
                }
            },
            Shape::Inline => {},
            _ if style.display == Display::TableCaption => {},
            _ => self.begin_other(),
        }
        if shape == Shape::Atom {
            self.show_space();
        }
        if shape != Shape::Inline {
            self.start_line();
        }
        if lines > 0 && is_wanted {
            self.show_space();
            self.pieces.push(Piece::Lines(lines));
        }
        match shape {
            Shape::Inline => self.children(node, style, block),
            Shape::Rows => {
                self.children(node, style, style);
                if let Some(around) = self.around.last_mut() {
                    around.after_cell = None;
                }
            },
            _ => self.inside(node, style),
        }
        if shape != Shape::Inline {
            self.start_line();
            self.at_start = shape != Shape::Atom;
        }
        if lines > 0 && is_wanted {
            self.show_space();
            self.pieces.push(Piece::Lines(lines));
        }
        if matches!(shape, Shape::Row | Shape::Cell) {
            let place = is_wanted.then(|| self.keep_place()).flatten();
            if let Some(around) = self.around.last_mut() {
                if shape == Shape::Row {
                    around.after_row = place;
                } else {
                    around.after_cell = place;
                }
            }
        }
    }

    fn text(&mut self, node: D::NodeId, style: &ComputedValues, block: &ComputedValues) {
        let Some(source) = self.dom.text(node).filter(|_| !self.is_drawing) else {
            return;
        };
        if source.chars().all(is_css_whitespace) {
            if self.holds() != Holds::Anything || arranges_items(block) {
                return;
            }
        } else {
            self.begin_other();
        }
        let shown = self.collapsed(source, style);
        self.push(&transformed(&shown, style));
    }

    fn collapsed(&mut self, source: &str, style: &ComputedValues) -> String {
        let is_wanted = self.is_wanted(style);
        let how = style.white_space_collapse;
        if matches!(
            how,
            WhiteSpaceCollapse::Preserve
                | WhiteSpaceCollapse::BreakSpaces
                | WhiteSpaceCollapse::PreserveSpaces
        ) {
            if source.is_empty() {
                return String::new();
            }
            self.show_space();
            let keeps_breaks = how != WhiteSpaceCollapse::PreserveSpaces;
            self.at_start = keeps_breaks && source.ends_with('\n');
            return match (is_wanted, keeps_breaks) {
                (false, _) => String::new(),
                (true, true) => source.to_owned(),
                (true, false) => source.replace(['\t', '\n'], " "),
            };
        }
        let mut shown = String::new();
        for character in source.chars() {
            if character == '\n' && how == WhiteSpaceCollapse::PreserveBreaks {
                self.start_line();
                if is_wanted {
                    shown.push('\n');
                }
            } else if is_css_whitespace(character) {
                if !self.at_start && self.space.is_none() && how != WhiteSpaceCollapse::Discard {
                    self.space = Some(is_wanted);
                }
            } else {
                match self.space.take() {
                    Some(true) if shown.is_empty() => self.push(" "),
                    Some(true) => shown.push(' '),
                    _ => {},
                }
                self.at_start = false;
                if is_wanted {
                    shown.push(character);
                }
            }
        }
        shown
    }
}
