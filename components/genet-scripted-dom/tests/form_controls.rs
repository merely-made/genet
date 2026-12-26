use genet_scripted_dom::ScriptedDom;
use layout_dom_api::{FormControl, LayoutDom, MeterLevel, Tick, color_well, control_label};

type Id = <ScriptedDom as LayoutDom>::NodeId;

fn body(html: &str) -> (ScriptedDom, Id) {
    let html = format!("<!doctype html><html><body>{html}</body></html>");
    let dom = ScriptedDom::from_serialized_document(&html);
    let mut open = vec![dom.document()];
    while let Some(id) = open.pop() {
        if dom
            .element_name(id)
            .is_some_and(|name| &*name.local == "body")
        {
            let control = dom.dom_children(id).next().unwrap();
            return (dom, control);
        }
        open.extend(dom.dom_children(id));
    }
    panic!("no body");
}

fn control(html: &str) -> Option<FormControl> {
    let (dom, id) = body(html);
    FormControl::of(&dom, id)
}

fn label(html: &str) -> Option<String> {
    let (dom, id) = body(html);
    control_label(&dom, id)
}

#[test]
fn every_control_says_what_it_shows() {
    use FormControl::*;
    for (html, expected) in [
        ("<input>", None),
        ("<input type=unknown>", None),
        ("<button>a</button>", None),
        ("<textarea></textarea>", None),
        ("<input type=SUBMIT>", Some(Button)),
        ("<input type=checkbox>", Some(CheckBox(Tick::Off))),
        ("<input type=checkbox checked>", Some(CheckBox(Tick::On))),
        (
            "<input type=checkbox switch checked>",
            Some(Switch { on: true }),
        ),
        ("<input type=radio>", Some(Radio { on: false })),
        ("<input type=file>", Some(File)),
        ("<input type=color>", Some(ColorWell)),
        ("<input type=time>", Some(Moment)),
        ("<select></select>", Some(DropDown)),
        ("<select size=1></select>", Some(DropDown)),
        ("<select size=0></select>", Some(DropDown)),
        ("<select size=3></select>", Some(ListBox { rows: 3 })),
        ("<select multiple></select>", Some(ListBox { rows: 4 })),
        (
            "<select multiple size=1></select>",
            Some(ListBox { rows: 1 }),
        ),
    ] {
        assert_eq!(control(html), expected, "{html}");
    }
}

#[test]
fn sliders_and_bars_measure_from_their_least_to_their_greatest_value() {
    use FormControl::*;
    for (html, expected) in [
        ("<input type=range>", Slider(0.5)),
        ("<input type=range value=30>", Slider(0.3)),
        ("<input type=range min=100 max=200 value=125>", Slider(0.25)),
        ("<input type=range value=900>", Slider(1.0)),
        ("<progress></progress>", Progress(None)),
        ("<progress value=.25></progress>", Progress(Some(0.25))),
        ("<progress value=3 max=4></progress>", Progress(Some(0.75))),
        ("<progress value=9 max=4></progress>", Progress(Some(1.0))),
        ("<progress value=.5 max=-4></progress>", Progress(Some(0.5))),
        ("<progress value=x></progress>", Progress(Some(0.0))),
        ("<progress value=' 5e-1x'></progress>", Progress(Some(0.5))),
    ] {
        assert_eq!(control(html), Some(expected), "{html}");
    }
}

#[test]
fn a_meter_is_better_the_nearer_it_is_to_its_best_part() {
    use MeterLevel::*;
    for (attributes, at, level) in [
        ("value=.5", 0.5, Good),
        ("value=5 max=10", 0.5, Good),
        ("value=.2 low=.3 high=.7", 0.2, Fair),
        ("value=.8 low=.3 high=.7", 0.8, Fair),
        ("value=.8 low=.3 high=.7 optimum=.9", 0.8, Good),
        ("value=.5 low=.3 high=.7 optimum=.9", 0.5, Fair),
        ("value=.2 low=.3 high=.7 optimum=.9", 0.2, Poor),
        ("value=.8 low=.3 high=.7 optimum=.1", 0.8, Poor),
        ("value=7 min=2 max=1", 0.0, Good),
    ] {
        let html = format!("<meter {attributes}></meter>");
        assert_eq!(
            control(&html),
            Some(FormControl::Meter { at, level }),
            "{html}"
        );
    }
}

#[test]
fn labels_come_from_values_options_and_names_of_files() {
    for (html, expected) in [
        ("<input type=submit>", Some("Submit")),
        ("<input type=reset>", Some("Reset")),
        ("<input type=button>", Some("")),
        ("<input type=submit value=''>", Some("")),
        ("<input type=submit value=' Go '>", Some(" Go ")),
        ("<input type=date value=2026-12-25>", Some("2026-12-25")),
        (
            "<input type=datetime-local value=2026-12-25T20:30>",
            Some("2026-12-25 20:30"),
        ),
        ("<input type=text value=a>", None),
        ("<select></select>", Some("")),
        ("<select><option>a<option>b</select>", Some("a")),
        ("<select><option>a<option selected>b</select>", Some("b")),
        (
            "<select><option disabled>a<option> b  c </select>",
            Some("b c"),
        ),
        ("<select disabled><option>a</select>", Some("a")),
        ("<select><option label=x>a</select>", Some("x")),
        (
            "<select><optgroup disabled><option>a</optgroup><option>b</select>",
            Some("b"),
        ),
        ("<select multiple><option>a</select>", None),
    ] {
        assert_eq!(label(html).as_deref(), expected, "{html}");
    }
}

#[test]
fn a_color_well_is_black_without_a_simple_color() {
    let color = |html| {
        let (dom, id) = body(html);
        color_well(&dom, id)
    };
    assert_eq!(color("<input type=color value=#ff8800>"), [255, 136, 0]);
    assert_eq!(color("<input type=color value=red>"), [0, 0, 0]);
    assert_eq!(color("<input type=color>"), [0, 0, 0]);
}
