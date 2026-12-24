use super::*;
use crate::{Driveable, Outcome, ProbeSnapshot, ProbeSurface, Progress, Scenario, SemanticState};
use genet_scripted_dom::ScriptedDom;

/// A page with one row of controls, 100 wide and 20 high each, that a script operates.
struct Page {
    dom: ScriptedDom,
    controls: Vec<Fake>,
    frame: u32,
    pointer: Vec<String>,
    typed: Vec<String>,
    requests: Vec<String>,
    /// In how many frames a request is answered, and with what.
    answer: (u32, Result<(), String>),
}

#[derive(Clone, Default)]
struct Fake {
    role: &'static str,
    name: &'static str,
    state: SemanticState<'static>,
    standing: Standing,
    /// The frame from which it is there.
    from: u32,
    /// How many frames it goes on moving.
    moves: u32,
    /// Whether scrolling brings it into view.
    comes: bool,
}

fn fake(role: &'static str, name: &'static str) -> Fake {
    Fake {
        role,
        name,
        ..Fake::default()
    }
}

impl Page {
    fn new(controls: Vec<Fake>) -> Self {
        let mut controls = controls;
        for (at, control) in controls.iter_mut().enumerate() {
            let place = [0.0, at as f32 * 20.0, 100.0, 20.0];
            control.standing.painted = Some(place);
            if !control.comes {
                control.standing.seen = Some(place);
            }
            control.standing.point = (50.0, at as f32 * 20.0 + 10.0);
        }
        Self {
            dom: ScriptedDom::new(),
            controls,
            frame: 0,
            pointer: Vec::new(),
            typed: Vec::new(),
            requests: Vec::new(),
            answer: (0, Ok(())),
        }
    }

    fn run(&mut self, script: &str) -> Outcome {
        let mut scenario = Scenario::parse(script).expect(script);
        while scenario.tick(self) == Progress::Running {
            self.frame += 1;
            assert!(self.frame < 500, "the script comes to an end");
        }
        scenario.finish()
    }

    fn refuses(&mut self, script: &str, why: &str) {
        let outcome = self.run(&format!("patience 5\n{script}"));
        assert!(!outcome.ok, "{script}: {:?}", outcome.log);
        let [said] = &outcome.log[..] else {
            panic!("{:?}", outcome.log);
        };
        assert!(said.contains(why), "{script}: {said}");
        assert!(self.typed.is_empty(), "nothing was typed");
    }
}

fn place(control: &Control) -> usize {
    let SemanticTarget::Contributed(at) = control.target else {
        unreachable!("only those are published");
    };
    at as usize
}

impl Automatable for Page {
    fn with_surfaces<R>(&self, f: impl FnOnce(&[ProbeSurface<'_>]) -> R) -> R {
        f(&[ProbeSurface {
            name: "page",
            dom: &self.dom,
            rect: [0.0, 0.0, 100.0, 100.0],
            sheet: "",
        }])
    }

    fn snapshot(&self) -> ProbeSnapshot {
        ProbeSnapshot::default()
    }

    fn drain_events(&mut self) -> Vec<String> {
        Vec::new()
    }

    fn act(&mut self, _: &str) -> bool {
        false
    }

    fn press(&mut self, x: f32, y: f32) {
        self.pointer.push(format!("press {x} {y}"));
        for (at, control) in self.controls.iter_mut().enumerate() {
            control.state.focused = control.state.takes_text && y as usize / 20 == at;
        }
    }

    fn moved(&mut self, x: f32, y: f32) {
        self.pointer.push(format!("move {x} {y}"));
    }

    fn release(&mut self, x: f32, y: f32) {
        self.pointer.push(format!("release {x} {y}"));
    }

    fn read_published<R>(
        &self,
        surface: &str,
        read: impl FnOnce(&[SemanticNode<'_>]) -> R,
    ) -> Option<R> {
        assert_eq!(surface, "page");
        let there = self.controls.iter().enumerate();
        let there = there.filter(|(_, control)| control.from <= self.frame);
        let nodes: Vec<_> = there
            .map(|(at, control)| SemanticNode {
                target: SemanticTarget::Contributed(at as u64),
                role: Some(control.role),
                name: Some(control.name),
                hidden: false,
                authored_key: None,
                opaque_address: None,
                depth: 1,
                state: control.state,
            })
            .collect();
        Some(read(&nodes))
    }

    fn standing(&self, control: &Control) -> Standing {
        let control = &self.controls[place(control)];
        let moved = |place: [f32; 4]| {
            let by = self.frame.min(control.moves) as f32;
            [place[0] + by, place[1], place[2], place[3]]
        };
        Standing {
            painted: control.standing.painted.map(moved),
            seen: control.standing.seen.map(moved),
            ..control.standing.clone()
        }
    }

    fn bring_into_view(&mut self, control: &Control) {
        let control = &mut self.controls[place(control)];
        if control.comes {
            control.standing.seen = control.standing.painted;
        }
    }

    fn type_over(&mut self, text: &str) -> Result<(), String> {
        self.typed.push(text.to_owned());
        Ok(())
    }

    fn request(&mut self, control: &Control, request: &SemanticRequest) -> Result<(), String> {
        self.requests
            .push(format!("{request:?} {}", place(control)));
        Ok(())
    }

    fn answer(&mut self) -> Option<Result<(), String>> {
        if self.answer.0 > 0 {
            self.answer.0 -= 1;
            self.controls.clear();
            return None;
        }
        Some(self.answer.1.clone())
    }
}

impl Driveable for Page {}

fn field(name: &'static str) -> Fake {
    let mut field = fake("textbox", name);
    field.state.takes_text = true;
    field
}

#[test]
fn a_click_moves_there_presses_and_lets_go() {
    let mut page = Page::new(vec![fake("button", "Open"), fake("button", "Save")]);
    let outcome = page.run(r#"click button "Save""#);
    assert!(outcome.ok, "{:?}", outcome.log);
    assert_eq!(outcome.log, [r#"clicked button "Save""#]);
    assert_eq!(page.pointer, ["move 50 30", "press 50 30", "release 50 30"]);
    page.pointer.clear();
    assert!(page.run(r#"hover button "Open""#).ok);
    assert_eq!(page.pointer, ["move 50 10"]);
}

#[test]
fn a_step_waits_until_the_control_is_there_still_and_in_view() {
    let mut late = fake("button", "Save");
    (late.from, late.moves, late.comes) = (4, 9, true);
    let mut page = Page::new(vec![late]);
    let outcome = page.run("expect no button\nclick button\nexpect button");
    assert!(outcome.ok, "{:?}", outcome.log);
    assert_eq!(outcome.log.len(), 3);
    assert!(outcome.log[1].starts_with(r#"clicked button "Save" after "#));
}

#[test]
fn a_field_is_pressed_and_typed_over() {
    let mut page = Page::new(vec![field("Name"), field("Place")]);
    let outcome = page.run("fill textbox \"Place\" with Ada  Lovelace\nfill textbox \"Name\" with");
    assert!(outcome.ok, "{:?}", outcome.log);
    assert_eq!(page.typed, ["Ada  Lovelace", ""]);
    let said = outcome.log.join(" ");
    assert!(
        !said.contains("Lovelace"),
        "a report holds no typed text: {said}"
    );
}

#[test]
fn a_request_goes_past_the_pointer_and_says_so() {
    let mut covered = fake("treeitem", "Harbor");
    covered.standing.covered_by = Some("a sheet".into());
    let mut page = Page::new(vec![covered, field("Name")]);
    let outcome = page.run("request expand treeitem\nrequest set-value textbox with Ada");
    assert!(outcome.ok, "{:?}", outcome.log);
    assert_eq!(outcome.log[0], r#"requested expand of treeitem "Harbor""#);
    assert!(page.pointer.is_empty());
    let asked = ["Expand 0", "SetValue(\"Ada\") 1"];
    assert_eq!(page.requests, asked);
}

#[test]
fn an_answer_counts_even_when_the_control_has_gone_with_it() {
    let mut page = Page::new(vec![fake("button", "Close")]);
    page.answer.0 = 1;
    let outcome = page.run("request click button\nexpect no button");
    assert!(outcome.ok, "{:?}", outcome.log);
    assert_eq!(page.requests.len(), 1);
    let mut page = Page::new(vec![fake("button", "Close")]);
    page.answer.1 = Err("nothing took it".into());
    page.refuses("request click button", "nothing took it");
}

#[test]
fn an_outline_goes_into_the_report_without_what_was_typed() {
    let mut name = field("Name");
    name.state.value = Some("Ada");
    let mut page = Page::new(vec![name, fake("button", "Save")]);
    let outcome = page.run("outline\noutline button");
    assert!(outcome.ok, "{:?}", outcome.log);
    let whole = ["surface:page", r#"textbox "Name""#, r#"button "Save""#];
    assert_eq!(outcome.log[..3], whole);
    assert_eq!(outcome.log[3..], [r#"button "Save""#]);
}

#[test]
fn each_thing_in_the_way_is_named() {
    let page = |change: fn(&mut Fake)| {
        let mut control = fake("button", "Save");
        change(&mut control);
        Page::new(vec![control])
    };
    let click = r#"click button "Save""#;
    page(|_| ()).refuses(
        r#"click button "Send""#,
        r#"nothing fits; there is button "Save""#,
    );
    page(|_| ()).refuses("click slider", "nothing fits");
    page(|_| ()).refuses("click surface:dock button", r#"there is no surface "dock""#);
    page(|_| ()).refuses("expect no button", r#"button "Save" is there"#);
    page(|_| ()).refuses("expect 2 button", r#"1 fit: button "Save""#);
    page(|it| it.standing.kept_away = Some("it lies behind a dialog".into()))
        .refuses(click, "it lies behind a dialog");
    page(|it| it.moves = 400).refuses(click, "it is moving");
    page(|it| it.state.disabled = true).refuses(click, "it is disabled");
    page(|it| it.standing.covered_by = Some("<div id=\"veil\">".into()))
        .refuses(click, "it is covered by <div id=\"veil\">");
    page(|_| ()).refuses("fill button with x", "it takes no text");
    page(|it| (it.state.takes_text, it.state.read_only) = (true, true))
        .refuses("fill button with x", "it can only be read");

    let mut empty = Page::new(vec![fake("button", "Save")]);
    empty.controls[0].standing.painted = Some([0.0; 4]);
    empty.refuses(click, "it has no size");
    let mut away = Page::new(vec![fake("button", "Save")]);
    away.controls[0].standing.seen = None;
    away.refuses(click, "doesn't come into view by scrolling");
    let mut two = Page::new(vec![fake("button", "Save"), fake("button", "Save")]);
    two.refuses(click, r#"2 fit: button "Save", button "Save""#);
    assert!(two.pointer.is_empty());
}

#[test]
fn a_step_that_is_written_wrong_stops_the_script_from_starting() {
    for (step, why) in [
        ("click buton", "line 1: \"buton\" is no role"),
        ("click button \"Save\" now", "\"now\" is left over"),
        ("fill textbox \"Name\"", "wants 'with'"),
        ("fill textbox \"Name\" secret", "wants 'with'"),
        (
            "request jump button",
            "\"jump\" is nothing that can be requested",
        ),
        ("request set-value textbox", "wants 'with'"),
        ("patience long", "patience wants a number of frames"),
    ] {
        let refused = Scenario::parse(step).err().expect(step);
        assert!(refused.contains(why), "{step}: {refused}");
        assert!(!refused.contains("secret"), "{refused}");
    }
}

#[test]
fn an_app_that_says_nothing_of_what_it_publishes_is_told_apart() {
    struct Mute(ScriptedDom);
    impl Automatable for Mute {
        fn with_surfaces<R>(&self, f: impl FnOnce(&[ProbeSurface<'_>]) -> R) -> R {
            f(&[ProbeSurface {
                name: "mute",
                dom: &self.0,
                rect: [0.0; 4],
                sheet: "",
            }])
        }
        fn snapshot(&self) -> ProbeSnapshot {
            ProbeSnapshot::default()
        }
        fn drain_events(&mut self) -> Vec<String> {
            Vec::new()
        }
        fn act(&mut self, _: &str) -> bool {
            false
        }
        fn press(&mut self, _: f32, _: f32) {}
        fn moved(&mut self, _: f32, _: f32) {}
        fn release(&mut self, _: f32, _: f32) {}
    }
    let mute = Mute(ScriptedDom::new());
    let refused = mute.find(&Locator::role("button")).unwrap_err();
    assert_eq!(refused, "mute doesn't say what is published of it");
}
