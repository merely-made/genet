use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use livery::PropertyId;

use super::*;
use crate::{Device, InteractionStates, StyleSet, resolve_styles};

type Id = <StaticDocument as LayoutDom>::NodeId;

struct Run {
    dom: StaticDocument,
    shown: StylePlane<Id>,
    transitions: Transitions<Id>,
}

fn styles(dom: &StaticDocument, css: &str) -> StylePlane<Id> {
    resolve_styles(
        dom,
        &StyleSet::cambium(&[css]),
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
    )
}

impl Run {
    fn new(body: &str, css: &str) -> Self {
        let dom = StaticDocument::parse(&format!("<html><body>{body}</body></html>"));
        let shown = styles(&dom, css);
        Self {
            dom,
            shown,
            transitions: Transitions::default(),
        }
    }

    fn flush(&mut self, css: &str, now_ms: f64) {
        self.flush_with(css, now_ms, |_| false);
    }

    fn flush_with(&mut self, css: &str, now_ms: f64, animated: impl Fn(PropertyId) -> bool) {
        let mut next = styles(&self.dom, css);
        self.transitions
            .update(&self.dom, &self.shown, &next, now_ms, |_, property| {
                animated(property)
            });
        self.transitions.apply(&mut next, now_ms);
        self.shown = next;
    }

    fn node(&self, id: &str) -> Id {
        fn find(dom: &StaticDocument, at: Id, id: &str) -> Option<Id> {
            (dom.attribute(at, &Namespace::default(), &LocalName::from("id")) == Some(id))
                .then_some(at)
                .or_else(|| dom.dom_children(at).find_map(|child| find(dom, child, id)))
        }
        find(&self.dom, self.dom.document(), id).expect(id)
    }

    fn value(&self, id: &str, property: PropertyId) -> String {
        self.of((self.node(id), None), property)
    }

    fn of(&self, target: StyleTarget<Id>, property: PropertyId) -> String {
        self.shown
            .computed_of(target)
            .expect("a style")
            .get(property)
            .to_css_string()
    }

    #[track_caller]
    fn follows(&mut self, css: &str, property: PropertyId, expected: &[(f64, &str)]) {
        for (now_ms, value) in expected {
            self.flush(css, *now_ms);
            assert_eq!(self.value("a", property), *value, "at {now_ms}ms");
        }
    }
}

#[test]
fn a_transition_waits_for_its_delay_and_follows_its_easing() {
    let transition = "#a { transition: width 100ms steps(2, end) 50ms; ";
    let mut run = Run::new("<div id=a></div>", &format!("{transition} width: 0px }}"));
    run.follows(
        &format!("{transition} width: 100px }}"),
        PropertyId::Width,
        &[
            (1000.0, "0px"),
            (1049.0, "0px"),
            (1099.0, "0px"),
            (1101.0, "50px"),
            (1149.0, "50px"),
            (1150.0, "100px"),
        ],
    );
    assert!(run.transitions.settled(1150.0));
    run.flush(&format!("{transition} width: 100px }}"), 1200.0);
    assert!(run.transitions.is_empty());
}

#[test]
fn a_negative_delay_starts_in_the_middle() {
    let transition = "#a { transition: width 100ms linear -40ms; ";
    let mut run = Run::new("<div id=a></div>", &format!("{transition} width: 0px }}"));
    run.follows(
        &format!("{transition} width: 100px }}"),
        PropertyId::Width,
        &[(0.0, "40px"), (30.0, "70px"), (60.0, "100px")],
    );
    let mut run = Run::new("<div id=a></div>", "#a { width: 0px }");
    run.flush(
        "#a { transition: width 100ms linear -100ms; width: 100px }",
        0.0,
    );
    assert!(run.transitions.is_empty());
    assert_eq!(run.value("a", PropertyId::Width), "100px");
}

#[test]
fn shorter_lists_repeat_and_the_last_name_wins() {
    let lists = "#a { transition-property: width, height, margin-left; \
                 transition-duration: 100ms, 200ms; transition-timing-function: linear; ";
    let mut run = Run::new(
        "<div id=a></div>",
        &format!("{lists} width: 0px; height: 0px; margin-left: 0px }}"),
    );
    let after = format!("{lists} width: 100px; height: 100px; margin-left: 100px }}");
    run.flush(&after, 0.0);
    run.flush(&after, 50.0);
    for (property, value) in [
        (PropertyId::Width, "50px"),
        (PropertyId::Height, "25px"),
        (PropertyId::MarginLeft, "50px"),
    ] {
        assert_eq!(run.value("a", property), value);
    }

    let lists = "#a { transition: width 100ms linear, all 400ms linear; ";
    let mut run = Run::new("<div id=a></div>", &format!("{lists} width: 0px }}"));
    let after = format!("{lists} width: 100px }}");
    run.flush(&after, 0.0);
    run.flush(&after, 100.0);
    assert_eq!(run.value("a", PropertyId::Width), "25px");
}

#[test]
fn every_element_and_pseudo_element_has_its_own_transitions() {
    let css = |size: u32, before: u32| {
        format!(
            "div, #a::before {{ transition: all 100ms linear }} \
             #a, #b {{ width: {size}px }} #b {{ transition-duration: 200ms }} \
             #a::before {{ content: 'x'; margin-left: {before}px }}"
        )
    };
    let mut run = Run::new("<div id=a><div id=b></div></div>", &css(0, 0));
    run.flush(&css(100, 10), 0.0);
    run.flush(&css(100, 10), 50.0);
    assert_eq!(run.value("a", PropertyId::Width), "50px");
    assert_eq!(run.value("b", PropertyId::Width), "25px");
    let before = (run.node("a"), Some(PseudoElement::Before));
    assert_eq!(run.of(before, PropertyId::MarginLeft), "5px");
}

#[test]
fn going_back_takes_as_long_as_it_took_to_get_there() {
    let css = |width: u32| format!("#a {{ transition: width 100ms linear; width: {width}px }}");
    let mut run = Run::new("<div id=a></div>", &css(0));
    run.follows(
        &css(100),
        PropertyId::Width,
        &[(0.0, "0px"), (20.0, "20px")],
    );
    run.follows(
        &css(0),
        PropertyId::Width,
        &[(20.0, "20px"), (30.0, "10px")],
    );
    run.follows(
        &css(100),
        PropertyId::Width,
        &[(30.0, "10px"), (75.0, "55px"), (120.0, "100px")],
    );
    assert!(run.transitions.settled(120.0));
}

#[test]
fn a_new_target_starts_from_the_current_value() {
    let css = |width: u32| format!("#a {{ transition: width 100ms linear; width: {width}px }}");
    let mut run = Run::new("<div id=a></div>", &css(0));
    run.follows(
        &css(100),
        PropertyId::Width,
        &[(0.0, "0px"), (50.0, "50px")],
    );
    run.follows(
        &css(250),
        PropertyId::Width,
        &[(50.0, "50px"), (100.0, "150px"), (150.0, "250px")],
    );
}

#[test]
fn only_what_the_list_still_names_keeps_running() {
    let css = |name: &str| {
        format!("#a {{ transition: {name} 100ms linear; width: 100px; height: 100px }}")
    };
    let mut run = Run::new("<div id=a></div>", "#a { width: 0px; height: 0px }");
    run.flush(&css("all"), 0.0);
    run.flush(&css("height"), 50.0);
    assert_eq!(run.value("a", PropertyId::Width), "100px");
    assert_eq!(run.value("a", PropertyId::Height), "50px");
}

#[test]
fn values_with_no_middle_change_at_once_unless_allowed() {
    for (behavior, early, late) in [("", "50px", "50px"), ("allow-discrete", "auto", "50px")] {
        let transition = format!("#a {{ transition: width 100ms linear {behavior}; ");
        let mut run = Run::new("<div id=a></div>", &format!("{transition} width: auto }}"));
        run.follows(
            &format!("{transition} width: 50px }}"),
            PropertyId::Width,
            &[(0.0, early), (49.0, early), (50.0, late), (100.0, "50px")],
        );
    }
}

#[test]
fn a_box_that_is_not_shown_has_no_transitions() {
    let css = |display: &str, width: u32| {
        format!(
            "#a {{ display: {display} }} \
             #b {{ transition: width 100ms linear; width: {width}px }}"
        )
    };
    let body = "<div id=a><div id=b></div></div>";
    let width = |run: &Run| run.value("b", PropertyId::Width);

    let mut run = Run::new(body, &css("none", 0));
    run.flush(&css("block", 100), 0.0);
    assert_eq!(width(&run), "100px");
    assert!(run.transitions.is_empty());

    run.flush(&css("block", 200), 10.0);
    run.flush(&css("block", 200), 60.0);
    assert_eq!(width(&run), "150px");
    run.flush(&css("none", 200), 70.0);
    assert!(run.transitions.is_empty());
    assert_eq!(width(&run), "200px");
}

#[test]
fn display_itself_can_wait_for_the_end() {
    let css = |display: &str, opacity: u32| {
        format!(
            "#a {{ transition: opacity 100ms linear, display 100ms allow-discrete; \
             display: {display}; opacity: {opacity} }}"
        )
    };
    let mut run = Run::new("<div id=a></div>", &css("block", 1));
    for (now_ms, display, opacity) in [
        (0.0, "block", "1"),
        (50.0, "block", "0.5"),
        (99.0, "block", "0.01"),
        (100.0, "none", "0"),
    ] {
        run.flush(&css("none", 0), now_ms);
        assert_eq!(run.value("a", PropertyId::Display), display, "{now_ms}");
        assert_eq!(run.value("a", PropertyId::Opacity), opacity, "{now_ms}");
    }
    run.flush(&css("none", 0), 101.0);
    assert!(run.transitions.is_empty());
}

#[test]
fn logical_and_shorthand_names_reach_their_properties() {
    for (name, property) in [
        ("inline-size", PropertyId::Width),
        ("margin", PropertyId::MarginTop),
        ("border", PropertyId::BorderTopWidth),
    ] {
        let css = |length: u32| {
            format!(
                "#a {{ transition: {name} 100ms linear; border: {length}px solid; \
                 margin: {length}px; width: {length}px }}"
            )
        };
        let mut run = Run::new("<div id=a></div>", &css(0));
        run.flush(&css(100), 0.0);
        run.flush(&css(100), 50.0);
        assert_eq!(run.value("a", property), "50px", "{name}");
    }
}

#[test]
fn a_color_that_follows_the_text_moves_with_its_own_endpoints() {
    let css = |color: &str, back: &str| {
        format!(
            "#a {{ transition: background-color 100ms linear; color: {color}; \
             background-color: {back} }}"
        )
    };
    let mut run = Run::new("<div id=a></div>", &css("rgb(200, 0, 0)", "currentcolor"));
    let after = css("rgb(200, 0, 0)", "rgb(0, 0, 100)");
    run.flush(&after, 0.0);
    run.flush(&after, 50.0);
    assert_eq!(
        run.value("a", PropertyId::BackgroundColor),
        "rgb(100, 0, 50)"
    );
}

#[test]
fn a_keyframe_animation_keeps_transitions_of_its_property_away() {
    let css = |width: u32| format!("#a {{ transition: all 100ms linear; width: {width}px }}");
    let mut run = Run::new("<div id=a></div>", &css(0));
    run.flush_with(&css(100), 0.0, |property| property == PropertyId::Width);
    assert!(run.transitions.is_empty());
    assert_eq!(run.value("a", PropertyId::Width), "100px");
}

#[test]
fn what_a_host_plays_is_not_the_styles_to_stop() {
    let css = "#a { opacity: 1 }";
    let mut run = Run::new("<div id=a></div>", css);
    let opacity = |value: &str| PropertyValue::parse(PropertyId::Opacity, value).unwrap();
    run.transitions.play(
        run.node("a"),
        PropertyId::Opacity,
        [opacity("0"), opacity("0.5")],
        0.0,
        100.0,
    );
    run.follows(
        css,
        PropertyId::Opacity,
        &[(0.0, "0"), (50.0, "0.25"), (100.0, "0.5"), (200.0, "0.5")],
    );
}
