use buckram::PhysicalRect;
use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, NodeKind};
use std::{fmt::Write, fs, path::Path};

const AHEM: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");
const WINDOW: (u32, u32) = (800, 600);
const TOLERANCE: f32 = 0.51;

type Node = <StaticDocument as LayoutDom>::NodeId;
type Run = [f32; 4];

#[derive(Default)]
struct Page {
    name: String,
    css: String,
    quirks: bool,
    differs: bool,
    boxes: Vec<(String, Option<Run>)>,
    texts: Vec<Vec<Run>>,
    body: String,
}

fn numbers(text: &str) -> Run {
    let values = text
        .split_whitespace()
        .map(|value| value.parse().unwrap_or_else(|_| panic!("a number: {text}")))
        .collect::<Vec<f32>>();
    values
        .try_into()
        .unwrap_or_else(|_| panic!("four numbers: {text}"))
}

fn runs(text: &str) -> Vec<Run> {
    let runs = text.split('|').map(str::trim);
    runs.filter(|run| !run.is_empty()).map(numbers).collect()
}

fn read(source: &str) -> Vec<Page> {
    let source = source.replace("\r\n", "\n");
    let mut parts = source.split("\n== ");
    let shared = parts.next().expect("the shared style sheet");
    let shared = shared.trim_start_matches("css:").trim();
    parts
        .map(|part| {
            let (name, mut rest) = part.split_once('\n').expect("a name and a page");
            let mut page = Page {
                name: name.trim().to_owned(),
                css: shared.to_owned(),
                ..Page::default()
            };
            while let Some(line) = rest.strip_prefix('.') {
                let (line, below) = line.split_once('\n').unwrap_or((line, ""));
                let (key, value) = line.split_once(' ').unwrap_or((line, ""));
                match key {
                    "css" => page.css.push_str(&format!(" {value}")),
                    "quirks" => page.quirks = true,
                    "differs" => page.differs = true,
                    "box" => {
                        let (id, rect) = value.split_once(' ').expect("a class and its box");
                        let rect = (rect != "none").then(|| numbers(rect));
                        page.boxes.push((id.to_owned(), rect));
                    },
                    "text" => page.texts.push(runs(value)),
                    _ => panic!("{name}: .{key}"),
                }
                rest = below;
            }
            page.body = rest.trim().to_owned();
            page
        })
        .collect()
}

fn named(dom: &StaticDocument, node: Node, name: &str) -> Option<Node> {
    let own = dom.element_name(node);
    if own.is_some_and(|own| own.local.as_str() == name) {
        return Some(node);
    }
    dom.dom_children(node)
        .find_map(|child| named(dom, child, name))
}

fn text_nodes(dom: &StaticDocument, node: Node, out: &mut Vec<Node>) {
    if dom.kind(node) == NodeKind::Text {
        out.push(node);
    }
    for child in dom.dom_children(node) {
        text_nodes(dom, child, out);
    }
}

fn lay_out(page: &Page) -> LiveryDocument<StaticDocument> {
    let doctype = if page.quirks { "" } else { "<!DOCTYPE html>" };
    let dom = StaticDocument::parse(&format!(
        "{doctype}<html><head></head><body>{}</body></html>",
        page.body
    ));
    let css = format!(
        "@font-face {{ font-family: a; src: url(a.ttf) }} {}",
        page.css
    );
    let device = Device::screen(WINDOW.0 as f32, WINDOW.1 as f32);
    let mut document = LiveryDocument::new(dom, StyleSet::page(&[&css]), device);
    document.set_font_resource("a.ttf", AHEM.to_vec());
    if page.css.contains("squares.ttf") {
        document.set_font_resource("squares.ttf", include_bytes!("pages/squares.ttf").to_vec());
    }
    document.frame(WINDOW.0, WINDOW.1).expect("a layout");
    document
}

fn found_box(document: &LiveryDocument<StaticDocument>, id: &str) -> Option<Run> {
    let dom = document.dom();
    let node = match id {
        "html" | "body" => named(dom, dom.document(), id),
        _ => dom.first_with_class(dom.document(), id),
    };
    let node = node?;
    let layout = document.retained_layout().expect("a layout");
    let parts: Vec<PhysicalRect> = match layout.inline_box_fragments(node) {
        Some(parts) => parts.to_vec(),
        None => layout
            .outer_box_fragments(node)
            .map(|part| **part)
            .collect(),
    };
    let edges = |part: &PhysicalRect| [part.x, part.y, part.x + part.width, part.y + part.height];
    let solid = parts
        .iter()
        .filter(|part| part.width > 0.0 && part.height > 0.0)
        .map(edges)
        .reduce(|[x, y, right, bottom], part| {
            [
                x.min(part[0]),
                y.min(part[1]),
                right.max(part[2]),
                bottom.max(part[3]),
            ]
        });
    let [x, y, right, bottom] = solid.or_else(|| parts.first().map(edges))?;
    Some([x, y, right - x, bottom - y])
}

fn found_texts(document: &LiveryDocument<StaticDocument>) -> Vec<Vec<Run>> {
    let dom = document.dom();
    let layout = document.retained_layout().expect("a layout");
    let mut nodes = Vec::new();
    let body = named(dom, dom.document(), "body").expect("a body");
    text_nodes(dom, body, &mut nodes);
    nodes
        .into_iter()
        .map(|node| {
            let shown = layout.shown_text(node).unwrap_or("");
            let mut runs: Vec<Run> = Vec::new();
            let clusters = layout.text_clusters();
            let mut clusters: Vec<_> = clusters.filter(|found| found.node == node).collect();
            clusters.sort_by_key(|cluster| cluster.range.start);
            for cluster in clusters {
                let text = shown.get(cluster.range.clone()).unwrap_or("");
                if text.trim().is_empty() || cluster.rect.width <= 0.0 {
                    continue;
                }
                let rect = cluster.rect;
                match runs.last_mut() {
                    Some([x, y, width, _])
                        if (*y - rect.y).abs() < 0.1 && (*x + *width - rect.x).abs() < 0.1 =>
                    {
                        *width += rect.width;
                    },
                    _ => runs.push([rect.x, rect.y, rect.width, rect.height]),
                }
            }
            runs
        })
        .collect()
}

fn same_box(found: Option<Run>, wanted: Option<Run>) -> bool {
    match (found, wanted) {
        (Some(found), Some(wanted)) => found
            .iter()
            .zip(wanted)
            .all(|(found, wanted)| (found - wanted).abs() <= TOLERANCE),
        (None, None) => true,
        _ => false,
    }
}

fn differences(page: &Page) -> String {
    let document = lay_out(page);
    let mut out = String::new();
    for (id, wanted) in &page.boxes {
        let found = found_box(&document, id);
        if !same_box(found, *wanted) {
            let _ = writeln!(out, "    {id}: found {found:?}, wanted {wanted:?}");
        }
    }
    let texts = found_texts(&document);
    for (index, wanted) in page.texts.iter().enumerate() {
        let found = texts.get(index).map_or(&[][..], Vec::as_slice);
        let same = found.len() == wanted.len()
            && (found.iter().zip(wanted))
                .all(|(found, wanted)| same_box(Some(*found), Some(*wanted)));
        if !same {
            let _ = writeln!(out, "    text {index}: found {found:?}, wanted {wanted:?}");
        }
    }
    out
}

fn check(file: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/pages")
        .join(file);
    let source = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    let pages = read(&source);
    assert!(!pages.is_empty(), "{file} holds pages");
    let mut out = String::new();
    for page in &pages {
        assert!(
            !page.boxes.is_empty() || !page.texts.is_empty(),
            "{file}, {}: what is compared",
            page.name
        );
        let found = differences(page);
        if found.is_empty() == page.differs {
            let _ = writeln!(out, "  {}", page.name);
            out.push_str(if page.differs {
                "    is as wanted now: remove its .differs line\n"
            } else {
                &found
            });
        }
    }
    assert!(out.is_empty(), "{file}:\n{out}");
}

macro_rules! pages {
    ($($file:ident),+ $(,)?) => {
        $(#[test]
        fn $file() {
            check(concat!(stringify!($file), ".txt"));
        })+

        #[test]
        fn every_page_file_is_compared() {
            let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pages");
            let mut found: Vec<_> = fs::read_dir(folder)
                .expect("the page files")
                .map(|entry| entry.expect("a file").path())
                .filter(|path| path.extension().is_some_and(|end| end == "txt"))
                .map(|path| path.file_stem().unwrap().to_string_lossy().into_owned())
                .collect();
            found.sort();
            assert_eq!(found, [$(stringify!($file)),+]);
        }
    };
}

pages!(
    aligned_blocks,
    balanced_columns,
    beside_floats,
    blocks,
    bottom_start_flex,
    centered_dialogs,
    clearance,
    clipped_axes,
    collapsed_spaces,
    containment,
    controls,
    empty_elements,
    fixed_tables,
    flex_items,
    flex_widths,
    float_widths,
    indents,
    inline_block_baselines,
    inline_blocks,
    inline_boxes,
    intrinsic_white_space,
    item_limits,
    justified_lines,
    keyword_heights,
    least_heights,
    line_breaks,
    line_directions,
    line_edges,
    negative_margins,
    open_columns,
    orthogonal_boxes,
    percentages,
    positioned_in_inlines,
    positioned_in_tables,
    positioned_percentages,
    positioned_sizes,
    quirks_images,
    quirks_lines,
    ratio_boxes,
    ratio_flex_items,
    ratio_keywords,
    repeated_columns,
    replaced_boxes,
    reviewed_boxes,
    reviewed_tables,
    right_to_left_blocks,
    root_boxes,
    spaced_floats,
    split_columns,
    split_inlines,
    stretched_sizes,
    table_boxes,
    table_columns,
    table_rows,
    tables,
    tabs,
    unusual_lines,
    vertical_padding,
    wrapped_flex_lines,
    wrapping_columns,
);
