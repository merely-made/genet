use genet_static_dom::StaticDocument;
use layout_dom_api::{LocalName, Namespace};

use super::*;
use crate::{InteractionStates, resolve_styles};

type Id = <StaticDocument as LayoutDom>::NodeId;

const KEYFRAMES: &str = "@keyframes go { to { margin-left: 100px } } \
    @keyframes drop { from { margin-top: 10px } to { margin-top: 20px; margin-left: 40px } } ";

struct Run {
    dom: StaticDocument,
    shown: StylePlane<Id>,
    animations: Animations<Id>,
}

impl Run {
    fn new(body: &str) -> Self {
        Self {
            dom: StaticDocument::parse(&format!("<html><body>{body}</body></html>")),
            shown: StylePlane::default(),
            animations: Animations::default(),
        }
    }

    fn flush(&mut self, css: &str, now_ms: f64) {
        let sheet = format!("{KEYFRAMES} {css}");
        let style_set = StyleSet::cambium(&[&sheet]);
        let device = Device::screen(800.0, 600.0);
        let states = InteractionStates::default();
        let mut styles = resolve_styles(&self.dom, &style_set, &device, &states);
        let page = AnimatedPage {
            dom: &self.dom,
            style_set: &style_set,
            device: &device,
            text: &mut TextSystem::new(),
            now_ms,
        };
        self.animations.update(page, &styles, None);
        self.animations.apply(&mut styles, now_ms);
        self.shown = styles;
    }

    fn node(&self, id: &str) -> Id {
        fn find(dom: &StaticDocument, at: Id, id: &str) -> Option<Id> {
            (dom.attribute(at, &Namespace::default(), &LocalName::from("id")) == Some(id))
                .then_some(at)
                .or_else(|| dom.dom_children(at).find_map(|child| find(dom, child, id)))
        }
        find(&self.dom, self.dom.document(), id).expect(id)
    }

    fn of(&self, target: StyleTarget<Id>, property: PropertyId) -> String {
        let style = self.shown.computed_of(target).expect("a style");
        style.get(property).to_css_string()
    }

    fn value(&self, property: PropertyId) -> String {
        self.of((self.node("a"), None), property)
    }

    #[track_caller]
    fn follows(&mut self, css: &str, property: PropertyId, expected: &[(f64, &str)]) {
        for (now_ms, value) in expected {
            self.flush(css, *now_ms);
            assert_eq!(self.value(property), *value, "at {now_ms}ms");
        }
    }
}

fn one() -> Run {
    Run::new("<div id=a></div>")
}

#[test]
fn an_animation_repeats_turns_and_holds() {
    let left = PropertyId::MarginLeft;
    one().follows(
        "#a { animation: go 100ms linear infinite }",
        left,
        &[
            (0.0, "0px"),
            (25.0, "25px"),
            (125.0, "25px"),
            (1_050.0, "50px"),
        ],
    );
    one().follows(
        "#a { animation: go 100ms linear 2 alternate both }",
        left,
        &[
            (0.0, "0px"),
            (75.0, "75px"),
            (125.0, "75px"),
            (200.0, "0px"),
        ],
    );
    one().follows(
        "#a { animation: go 100ms linear 100ms reverse both }",
        left,
        &[
            (0.0, "100px"),
            (125.0, "75px"),
            (200.0, "0px"),
            (900.0, "0px"),
        ],
    );
    one().follows(
        "#a { animation: go 1s -10s linear 1.5 normal forwards paused }",
        left,
        &[(0.0, "50px"), (500.0, "50px")],
    );
}

#[test]
fn without_a_fill_only_the_time_of_the_animation_shows() {
    let css = "#a { margin-left: 7px; animation: go 100ms linear 100ms }";
    let mut run = one();
    run.follows(
        css,
        PropertyId::MarginLeft,
        &[(0.0, "7px"), (150.0, "53.5px"), (200.0, "7px")],
    );
    assert!(run.animations.settled(200.0));
    assert!(!run.animations.show(200.0));
    assert!(!run.animations.settled(150.0));
}

#[test]
fn a_style_change_keeps_the_clock_and_a_pause_stops_it() {
    let css = |more: &str| format!("#a {{ animation: go 100ms linear infinite; {more} }}");
    let mut run = one();
    run.flush(&css(""), 1_000.0);
    run.flush(&css("color: red"), 1_030.0);
    assert_eq!(run.value(PropertyId::MarginLeft), "30px");
    run.flush(&css("animation-play-state: paused"), 1_040.0);
    run.flush(&css("animation-play-state: paused"), 1_090.0);
    assert_eq!(run.value(PropertyId::MarginLeft), "40px");
    assert!(run.animations.settled(1_090.0));
    run.flush(&css(""), 2_000.0);
    run.flush(&css(""), 2_010.0);
    assert_eq!(run.value(PropertyId::MarginLeft), "50px");
    run.flush("", 2_020.0);
    assert_eq!(run.value(PropertyId::MarginLeft), "0px");
    run.flush(&css(""), 2_030.0);
    assert_eq!(run.value(PropertyId::MarginLeft), "0px");
}

#[test]
fn a_later_animation_wins_and_starts_from_what_the_earlier_one_shows() {
    let css = "#a { animation: go 100ms linear, drop 200ms linear }";
    let mut run = one();
    run.flush(css, 0.0);
    run.flush(css, 50.0);
    assert_eq!(run.value(PropertyId::MarginTop), "12.5px");
    assert_eq!(run.value(PropertyId::MarginLeft), "47.5px");
    run.flush("#a { animation: drop 200ms linear, go 100ms linear }", 50.0);
    assert_eq!(run.value(PropertyId::MarginLeft), "55px");
}

#[test]
fn generated_boxes_and_every_element_have_animations_of_their_own() {
    let css = "#a::after { content: 'x'; margin-left: 10px; animation: go 100ms linear } \
        #b { animation: drop 100ms linear }";
    let mut run = Run::new("<div id=a></div><p id=b></p>");
    run.flush(css, 0.0);
    run.flush(css, 50.0);
    let after = Some(buckram::PseudoElement::After);
    let (a, b) = (run.node("a"), run.node("b"));
    assert_eq!(run.of((a, after), PropertyId::MarginLeft), "55px");
    assert_eq!(run.of((a, None), PropertyId::MarginLeft), "0px");
    assert_eq!(run.of((b, None), PropertyId::MarginTop), "15px");
}

#[test]
fn keyframes_take_css_wide_words_and_variables() {
    let css = "@keyframes mix { from { margin-left: var(--far); color: inherit } \
            to { margin-left: initial; color: blue; margin-inline-end: 2em } } \
        body { color: red } \
        #a { --far: 80px; margin-left: 5px; color: green; font-size: 10px; \
            animation: mix 100ms linear }";
    let mut run = one();
    run.flush(css, 0.0);
    assert_eq!(run.value(PropertyId::MarginLeft), "80px");
    assert_eq!(run.value(PropertyId::Color), "rgb(255, 0, 0)");
    run.flush(css, 50.0);
    assert_eq!(run.value(PropertyId::MarginLeft), "40px");
    assert_eq!(run.value(PropertyId::MarginRight), "10px");
    assert_eq!(run.value(PropertyId::Color), "rgb(128, 0, 128)");
}

#[test]
fn each_keyframe_eases_the_way_to_the_next() {
    let css = "@keyframes steps { 0% { margin-left: 0px; animation-timing-function: steps(2) } \
            50% { margin-left: 100px } 50% { margin-left: 50px } to { margin-left: 150px } } \
        #a { animation: steps 100ms linear }";
    one().follows(
        css,
        PropertyId::MarginLeft,
        &[(0.0, "0px"), (20.0, "0px"), (30.0, "25px"), (75.0, "100px")],
    );
}

#[test]
fn a_missing_rule_or_a_hidden_element_has_no_animation() {
    let mut run = one();
    run.flush("#a { animation: nowhere 100ms }", 0.0);
    assert!(run.animations.running.is_empty());
    run.flush("body { display: none } #a { animation: go 100ms }", 0.0);
    assert!(run.animations.running.is_empty());
    let css = "#a { animation: go 100ms linear }";
    run.flush(css, 500.0);
    run.flush(css, 550.0);
    assert_eq!(run.value(PropertyId::MarginLeft), "50px");
}
