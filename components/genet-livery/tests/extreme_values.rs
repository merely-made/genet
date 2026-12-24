use std::fmt::Write as _;
use std::panic::catch_unwind;
use std::sync::Mutex;

use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_scripted_dom::ScriptedDom;
use livery::{PropertyId, canonicalize_specified_value};

const VALUES: &[&str] = &[
    "3e38",
    "1e-38",
    "-2147483648",
    "3e38%",
    "-3e38%",
    "3e38px",
    "-3e38px",
    "1e-38px",
    "3e38em",
    "calc(infinity * 1px)",
    "calc(NaN * 1px)",
    "3e38fr",
    "1e-38fr",
    "span 2147483647",
    "3e38 / 1e-38",
    "1e-38 / 3e38",
    "scale(3e38)",
    "translate(3e38px)",
    "3e38px solid red",
];

const BOXES: &str = "text <span class=x>one two</span>\
    <b class=x style='display:inline-block'>four</b>\
    <div class=x style='display:flex;width:200px'><i class=x>a</i><i>b b</i></div>\
    <div class=x style='display:grid;grid-template-columns:50px 1fr'><i class=x>a</i><i>b b</i></div>\
    <table class=x><tr class=x><td class=x>c</td><td>d</td></tr></table>\
    <div class=x style='columns:2'>one two three<p class=x>six</p></div>\
    <div class=x style='float:left'>f</div>\
    <div class=x style='position:relative'><u class=x style='position:absolute;left:1px'>p</u></div>";

fn endless_boxes(property: &str, values: &[&str]) -> usize {
    let mut sheet = String::new();
    let mut page = String::new();
    for (index, value) in values.iter().enumerate() {
        writeln!(sheet, ".v{index} .x {{ {property}: {value} }}").unwrap();
        write!(page, "<div class=v{index}><div class=x>{BOXES}</div></div>").unwrap();
    }
    let dom = ScriptedDom::from_serialized_document(&page);
    let styles = StyleSet::cambium(&[&sheet]);
    let mut document = LiveryDocument::new(dom, styles, Device::screen(400.0, 300.0));
    document.frame(400, 300).expect("a frame");
    let layout = document.retained_layout().expect("a layout");
    let fragments = layout.fragments();
    layout
        .boxes()
        .iter()
        .flat_map(|(id, _)| fragments.fragments_for_box(id))
        .filter(|rect| {
            let sides = [rect.x, rect.y, rect.width, rect.height];
            sides.iter().any(|side| !side.is_finite())
        })
        .count()
}

#[test]
fn no_extreme_value_breaks_layout() {
    let cases = PropertyId::ALL.iter().filter_map(|property| {
        let name = property.metadata().name;
        let mut values = VALUES.to_vec();
        values.retain(|value| canonicalize_specified_value(name, value).is_some());
        (!values.is_empty()).then_some((name, values))
    });
    let cases = Mutex::new(cases);
    let failures = Mutex::new(Vec::new());
    let next = || cases.lock().unwrap().next();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some((name, values)) = next() {
                    match catch_unwind(|| endless_boxes(name, &values)) {
                        Ok(0) => {},
                        Ok(count) => failures
                            .lock()
                            .unwrap()
                            .push(format!("{name}: {count} endless boxes")),
                        Err(_) => failures.lock().unwrap().push(format!("{name}: a panic")),
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{failures:#?}");
}
