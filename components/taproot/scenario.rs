use crate::operate::{self, Attempt, Tried, outlined};
use crate::{Automatable, AutomatableExt, Locator, Match, Selector, text_present};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmp {
    Eq,
    Ge,
    Le,
    Contains,
}

pub const DEFAULT_WAIT_CAP: u32 = 600;

/// How many frames a step waits until the control it names can be used.
pub const DEFAULT_PATIENCE: u32 = 300;

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Act(String),
    ActId(String),
    Click(Selector),
    Use(Attempt),
    Patience(u32),
    Outline(Option<Locator>),
    SelectText(String),
    Settle(u32),
    Wait(u32),
    Log(String),
    Capture(String),
    AssertText(String),
    AssertEvent(String),
    AssertSnap {
        field: String,
        cmp: Cmp,
        value: String,
    },
    App(String),
}

pub trait Driveable: Automatable {
    fn capture(&mut self, name: &str) -> bool {
        let _ = name;
        true
    }

    fn app_step(&mut self, line: &str) -> Result<(), String> {
        Err(format!("unknown verb: {line}"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Running,
    Done,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub ok: bool,
    pub log: Vec<String>,
}

pub struct Scenario {
    steps: Vec<Step>,
    idx: usize,
    settle: u32,
    wait: Option<(u32, u32)>,
    patience: u32,
    trying: Option<Attempt>,
    failed: bool,
    log: Vec<String>,
    events: Vec<String>,
}

impl Scenario {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut steps = Vec::new();
        for (n, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            steps.push(parse_step(line).map_err(|e| format!("line {}: {e}", n + 1))?);
        }
        Ok(Self {
            steps,
            idx: 0,
            settle: 0,
            wait: None,
            patience: DEFAULT_PATIENCE,
            trying: None,
            failed: false,
            log: Vec::new(),
            events: Vec::new(),
        })
    }

    pub fn tick(&mut self, app: &mut impl Driveable) -> Progress {
        self.events.extend(app.drain_events());
        if self.settle > 0 {
            self.settle -= 1;
            return Progress::Running;
        }
        if let Some((left, spent)) = self.wait {
            match app.busy() {
                Some(false) => {
                    self.wait = None;
                    self.log.push(format!("waited {spent} frames"));
                },
                Some(true) if left > 0 => {
                    self.wait = Some((left - 1, spent + 1));
                    return Progress::Running;
                },
                Some(true) => {
                    self.wait = None;
                    self.log
                        .push(format!("wait: still busy after {spent} frames"));
                    self.events.push(format!("wait-timeout {spent}"));
                },
                None => {
                    if spent == 0 {
                        self.log
                            .push("wait: app reports no quiescence; using the cap".to_string());
                    }
                    if left > 0 {
                        self.wait = Some((left - 1, spent + 1));
                        return Progress::Running;
                    }
                    self.wait = None;
                },
            }
        }
        if let Some(attempt) = self.trying.take() {
            self.attempt(attempt, app);
            return Progress::Running;
        }
        let Some(step) = self.steps.get(self.idx).cloned() else {
            return Progress::Done;
        };
        self.idx += 1;
        self.run(step, app);
        Progress::Running
    }

    pub fn finish(&self) -> Outcome {
        Outcome {
            ok: !self.failed,
            log: self.log.clone(),
        }
    }

    fn fail(&mut self, why: String) {
        self.failed = true;
        self.log.push(format!("FAIL: {why}"));
    }

    fn attempt(&mut self, mut attempt: Attempt, app: &mut impl Driveable) {
        let tried = attempt.go(app);
        let frames = attempt.frames();
        match tried {
            Tried::Done(done) if frames > 2 => {
                self.log.push(format!("{done} after {frames} frames"));
            },
            Tried::Done(done) => self.log.push(done),
            Tried::Waits if frames < self.patience => self.trying = Some(attempt),
            Tried::Waits => self.fail(attempt.failure()),
        }
    }

    fn run(&mut self, step: Step, app: &mut impl Driveable) {
        match step {
            Step::Act(label) => {
                if !app.act(&label) {
                    self.fail(format!("act: no command '{label}'"));
                }
            },
            Step::ActId(id) => {
                if !app.act_id(&id) {
                    self.fail(format!("act: command id '{id}' was absent or refused"));
                }
            },
            Step::Click(sel) => {
                if !app.click(&sel) {
                    self.events
                        .push(format!("interaction-missed {}", describe(&sel)));
                }
            },
            Step::Use(attempt) => self.attempt(attempt, app),
            Step::Patience(frames) => self.patience = frames,
            Step::Outline(within) => match outlined(app, within.as_ref()) {
                Ok(lines) => self.log.extend(lines),
                Err(why) => self.fail(format!("outline: {why}")),
            },
            Step::SelectText(text) => match app.select_text(&text) {
                Ok(true) => {},
                Ok(false) => self
                    .events
                    .push(format!("interaction-missed text '{text}'")),
                Err(message) => self.fail(format!("select-text '{text}': {message}")),
            },
            Step::Settle(n) => self.settle = n,
            Step::Wait(cap) => self.wait = Some((cap, 0)),
            Step::Log(text) => self.log.push(text),
            Step::Capture(name) => {
                if app.capture(&name) {
                    self.log.push(format!("captured {name}"));
                } else {
                    self.fail(format!("capture '{name}' failed"));
                }
            },
            Step::AssertText(substr) => {
                let present = app.with_surfaces(|s| text_present(s, &substr));
                if !present {
                    self.fail(format!("assert text '{substr}': not on any surface"));
                }
            },
            Step::AssertEvent(substr) => {
                if !self.events.iter().any(|e| e.contains(&substr)) {
                    self.fail(format!(
                        "assert event '{substr}': not in the stream (last: {:?})",
                        self.events.iter().rev().take(6).collect::<Vec<_>>()
                    ));
                }
            },
            Step::AssertSnap { field, cmp, value } => {
                let snap = app.snapshot();
                let got = if field == "focused" {
                    snap.focused.clone()
                } else {
                    snap.field(&field).map(str::to_string)
                };
                match got {
                    Some(got) if compare(&got, cmp, &value) => {},
                    Some(got) => self.fail(format!(
                        "assert snap {field} {cmp:?} '{value}': got '{got}'"
                    )),
                    None => self.fail(format!("assert snap {field}: no such field")),
                }
            },
            Step::App(line) => {
                if let Err(msg) = app.app_step(&line) {
                    self.fail(msg);
                }
            },
        }
    }
}

fn compare(got: &str, cmp: Cmp, want: &str) -> bool {
    match cmp {
        Cmp::Eq => got == want,
        Cmp::Contains => got.contains(want),
        Cmp::Ge | Cmp::Le => match (got.parse::<f64>(), want.parse::<f64>()) {
            (Ok(a), Ok(b)) => {
                if matches!(cmp, Cmp::Ge) {
                    a >= b
                } else {
                    a <= b
                }
            },
            _ => false,
        },
    }
}

fn describe(sel: &Selector) -> String {
    let base = match &sel.matcher {
        Match::Class(c) => format!(".{c}"),
        Match::Role(r) => format!("role:{r}"),
        Match::Key(key) => format!("key:{key}"),
    };
    let mut out = base;
    if let Some(t) = &sel.text {
        out.push_str(&format!(" '{t}'"));
    }
    if let Some((n, v)) = &sel.attr {
        out.push_str(&format!(" @{n}={v}"));
    }
    out
}

/// Whether a click goes by a selector, which takes the first that contains the text. Any other
/// names its control by a `Locator`.
fn is_by_selector(rest: &str) -> bool {
    let (mut head, tail) = split_first(rest);
    if head.starts_with("surface:") {
        head = split_first(tail).0;
    }
    [".", "role:", "key:"]
        .iter()
        .any(|start| head.starts_with(start))
}

fn parse_step(line: &str) -> Result<Step, String> {
    let (verb, rest) = split_first(line);
    if !(verb == "click" && is_by_selector(rest))
        && let Some(attempt) = Attempt::parse(verb, rest)
    {
        return attempt.map(Step::Use);
    }
    match verb {
        "patience" => match rest.parse() {
            Ok(frames) => Ok(Step::Patience(frames)),
            Err(_) => Err(format!("patience wants a number of frames, got {rest:?}")),
        },
        "outline" if rest.is_empty() => Ok(Step::Outline(None)),
        "outline" => Ok(Step::Outline(Some(operate::whole(rest)?))),
        "act" => {
            if let Some(id) = rest.strip_prefix("id:") {
                if id.is_empty() || id.contains(char::is_whitespace) {
                    return Err("act id: wants one nonempty action id".into());
                }
                Ok(Step::ActId(id.to_string()))
            } else {
                Ok(Step::Act(rest.to_string()))
            }
        },
        "settle" => Ok(Step::Settle(rest.trim().parse().unwrap_or(1))),
        "wait" => Ok(Step::Wait(rest.trim().parse().unwrap_or(DEFAULT_WAIT_CAP))),
        "log" => Ok(Step::Log(rest.to_string())),
        "capture" => Ok(Step::Capture(rest.trim().to_string())),
        "click" => Ok(Step::Click(parse_selector(rest)?)),
        "select-text" if !rest.is_empty() => Ok(Step::SelectText(rest.to_string())),
        "select-text" => Err("select-text wants retained text".into()),
        "assert" => {
            let (kind, arg) = split_first(rest);
            match kind {
                "text" => Ok(Step::AssertText(arg.to_string())),
                "event" => Ok(Step::AssertEvent(arg.to_string())),
                "snap" => {
                    let parts: Vec<&str> = arg.splitn(3, char::is_whitespace).collect();
                    match parts.as_slice() {
                        [field, op, value] => Ok(Step::AssertSnap {
                            field: field.to_string(),
                            cmp: parse_cmp(op)?,
                            value: value.trim().to_string(),
                        }),
                        _ => Err("assert snap wants '<field> <op> <value>'".into()),
                    }
                },
                _ => Ok(Step::App(line.to_string())),
            }
        },
        _ => Ok(Step::App(line.to_string())),
    }
}

fn parse_cmp(op: &str) -> Result<Cmp, String> {
    match op {
        "==" => Ok(Cmp::Eq),
        ">=" => Ok(Cmp::Ge),
        "<=" => Ok(Cmp::Le),
        "~" => Ok(Cmp::Contains),
        _ => Err(format!("assert snap op wants ==|>=|<=|~, got '{op}'")),
    }
}

pub fn parse_selector(rest: &str) -> Result<Selector, String> {
    let (head, tail) = split_first(rest.trim());
    let (scope, head, tail) = if let Some(surface) = head.strip_prefix("surface:") {
        if surface.is_empty() {
            return Err("click surface wants a nonempty name".into());
        }
        let (head, tail) = split_first(tail);
        (Some(surface), head, tail)
    } else {
        (None, head, tail)
    };
    let mut sel = if let Some(class) = head.strip_prefix('.') {
        Selector::class(class)
    } else if let Some(role) = head.strip_prefix("role:") {
        Selector::role(role)
    } else if let Some(key) = head.strip_prefix("key:").filter(|key| !key.is_empty()) {
        Selector::key(key)
    } else {
        return Err(format!(
            "selector wants '.class', 'role:name' or 'key:value', got '{head}'"
        ));
    };
    if let Some(scope) = scope {
        sel = sel.on_surface(scope);
    }
    let tail = tail.trim();
    if let Some(attr) = tail.strip_prefix('@') {
        let (name, value) = attr
            .split_once('=')
            .ok_or_else(|| "click @attr wants 'name=value'".to_string())?;
        sel = sel.with_attr(name, value);
    } else if !tail.is_empty() {
        sel = sel.containing(tail);
    }
    Ok(sel)
}

fn split_first(line: &str) -> (&str, &str) {
    match line.trim().split_once(char::is_whitespace) {
        Some((a, b)) => (a, b.trim()),
        None => (line.trim(), ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ProbeSnapshot, ProbeSurface, TextTarget};
    use genet_scripted_dom::ScriptedDom;
    use layout_dom_api::{LayoutDom, LayoutDomMut, LocalName, Namespace, QualName};

    fn qual(local: &str) -> QualName {
        QualName::new(None, Namespace::from(""), LocalName::from(local))
    }

    struct MockApp {
        dom: ScriptedDom,
        acted: Vec<String>,
        captured: Vec<String>,
        pressed: Vec<(f32, f32)>,
        moved: Vec<(f32, f32)>,
        released: Vec<(f32, f32)>,
        busy_for: Option<u32>,
    }

    impl MockApp {
        fn new() -> Self {
            let mut dom = ScriptedDom::new();
            let root = dom.document();
            let tab = dom.create_element(qual("div"));
            dom.set_attribute(tab, qual("class"), "tab");
            dom.set_attribute(
                tab,
                qual("style"),
                "position:absolute;left:0px;top:0px;width:80px;height:24px;",
            );
            let t = dom.create_text("Nodes");
            dom.append_child(tab, t);
            dom.append_child(root, tab);
            Self {
                dom,
                acted: Vec::new(),
                captured: Vec::new(),
                pressed: Vec::new(),
                moved: Vec::new(),
                released: Vec::new(),
                busy_for: None,
            }
        }

        fn busy_for(mut self, frames: u32) -> Self {
            self.busy_for = Some(frames);
            self
        }
    }

    impl Automatable for MockApp {
        fn with_surfaces<R>(&self, f: impl FnOnce(&[ProbeSurface<'_>]) -> R) -> R {
            f(&[ProbeSurface {
                name: "mock",
                dom: &self.dom,
                rect: [0.0, 0.0, 200.0, 100.0],
                sheet: "",
            }])
        }
        fn selector_target(&self, selector: &Selector) -> crate::SelectorTarget {
            self.with_surfaces(|surfaces| crate::resolve_estimated_fixture(surfaces, selector))
                .map_or(crate::SelectorTarget::Miss, crate::SelectorTarget::Hit)
        }
        fn snapshot(&self) -> ProbeSnapshot {
            ProbeSnapshot::default()
                .with_focus("Example Domain")
                .with_field("node-count", "12")
        }
        fn text_target(&self, text: &str) -> Result<Option<TextTarget>, String> {
            match text {
                "select me" => Ok(Some(TextTarget {
                    anchor: (10.0, 20.0),
                    focus: (50.0, 60.0),
                })),
                "ambiguous" => Err("more than one retained surface matched".into()),
                _ => Ok(None),
            }
        }
        fn drain_events(&mut self) -> Vec<String> {
            Vec::new()
        }
        fn act(&mut self, label: &str) -> bool {
            self.acted.push(label.to_string());
            label != "Nonexistent"
        }
        fn press(&mut self, x: f32, y: f32) {
            self.pressed.push((x, y));
        }
        fn moved(&mut self, x: f32, y: f32) {
            self.moved.push((x, y));
        }
        fn release(&mut self, x: f32, y: f32) {
            self.released.push((x, y));
        }
        fn busy(&mut self) -> Option<bool> {
            let left = self.busy_for?;
            self.busy_for = Some(left.saturating_sub(1));
            Some(left > 0)
        }
    }

    impl Driveable for MockApp {
        fn capture(&mut self, name: &str) -> bool {
            self.captured.push(name.to_string());
            true
        }
    }

    fn run(text: &str, app: &mut MockApp) -> Outcome {
        let mut sc = Scenario::parse(text).expect("parse");
        for _ in 0..1000 {
            if sc.tick(app) == Progress::Done {
                break;
            }
        }
        sc.finish()
    }

    #[test]
    fn surface_selector_token_keeps_role_class_text_and_attribute_meanings() {
        assert_eq!(
            parse_selector("surface:contributed role:button Reset all controls").unwrap(),
            Selector::role("button")
                .containing("Reset all controls")
                .on_surface("contributed")
        );
        assert_eq!(
            parse_selector("surface:contributed .control @data-key=stable").unwrap(),
            Selector::class("control")
                .with_attr("data-key", "stable")
                .on_surface("contributed")
        );
        assert!(parse_selector("surface: role:button").is_err());
        assert!(parse_selector("surface:contributed").is_err());
        assert_eq!(
            parse_selector("surface:contributed key:settings/mode").unwrap(),
            Selector::key("settings/mode").on_surface("contributed"),
        );
        assert!(parse_selector("key:").is_err());
        assert_eq!(
            parse_selector("role:button surface:literal").unwrap(),
            Selector::role("button").containing("surface:literal")
        );
    }

    #[test]
    fn a_generic_scenario_runs_green() {
        let mut app = MockApp::new();
        let out = run(
            "# a full generic pass\n\
             act Open something\n\
             settle 2\n\
             click .tab Nodes\n\
             assert text Nodes\n\
             assert snap focused ~ Example\n\
             assert snap node-count >= 10\n\
             capture 01_shot\n\
             log done",
            &mut app,
        );
        assert!(out.ok, "log: {:?}", out.log);
        assert_eq!(app.acted, ["Open something"]);
        assert_eq!(app.captured, ["01_shot"]);
        assert_eq!(app.pressed, [(40.0, 12.0)]);
    }

    #[test]
    fn wait_holds_until_the_app_reports_quiet() {
        let mut app = MockApp::new().busy_for(3);
        let out = run("wait 100\nlog done", &mut app);
        assert!(out.ok, "log: {:?}", out.log);
        assert!(
            out.log.iter().any(|l| l == "waited 3 frames"),
            "the wait reports its real cost: {:?}",
            out.log
        );
    }

    #[test]
    fn wait_gives_up_at_the_cap_loudly() {
        let mut app = MockApp::new().busy_for(9_999);
        let out = run("wait 5\nassert event wait-timeout", &mut app);
        assert!(out.ok, "the timeout is assertable: {:?}", out.log);
        assert!(
            out.log.iter().any(|l| l.contains("still busy after 5")),
            "and it says so in the log: {:?}",
            out.log
        );
    }

    #[test]
    fn wait_without_a_quiescence_report_burns_the_cap_and_says_so() {
        let mut app = MockApp::new();
        let mut sc = Scenario::parse("wait 4\nlog done").expect("parse");
        let mut ticks = 0;
        while sc.tick(&mut app) != Progress::Done && ticks < 100 {
            ticks += 1;
        }
        let out = sc.finish();
        assert!(out.ok, "log: {:?}", out.log);
        assert!(
            out.log.iter().any(|l| l.contains("no quiescence")),
            "the fallback is stated, not silent: {:?}",
            out.log
        );
        assert!(
            ticks >= 4,
            "burned the cap rather than returning instantly: {ticks}"
        );
    }

    #[test]
    fn action_id_has_its_own_dispatch_and_does_not_try_the_label_hook() {
        assert!(
            matches!(parse_step("act id:session:save"), Ok(Step::ActId(id)) if id == "session:save")
        );
        assert!(parse_step("act id:").is_err());
        assert!(parse_step("act id:session:save extra").is_err());
        let mut app = MockApp::new();
        let out = run("act id:absent", &mut app);
        assert!(!out.ok);
        assert!(
            out.log
                .iter()
                .any(|line| line.contains("command id 'absent'"))
        );
    }

    #[test]
    fn a_failed_assert_fails_the_run() {
        let mut app = MockApp::new();
        let out = run("assert snap node-count >= 99", &mut app);
        assert!(!out.ok);
        assert!(
            out.log.iter().any(|l| l.contains("node-count")),
            "{:?}",
            out.log
        );
    }

    #[test]
    fn a_click_miss_attributes_itself_and_is_assertable() {
        let mut app = MockApp::new();
        let out = run(
            "click .tab Nope\n\
             assert event interaction-missed .tab 'Nope'",
            &mut app,
        );
        assert!(out.ok, "log: {:?}", out.log);
        assert!(app.pressed.is_empty(), "a miss must not press");
    }

    #[test]
    fn text_selection_is_a_probe_owned_pointer_gesture() {
        let mut app = MockApp::new();
        let out = run("select-text select me", &mut app);
        assert!(out.ok, "log: {:?}", out.log);
        assert_eq!(app.pressed, [(10.0, 20.0)]);
        assert_eq!(app.moved, [(30.0, 40.0), (50.0, 60.0)]);
        assert_eq!(app.released, [(50.0, 60.0)]);
    }

    #[test]
    fn ambiguous_text_selection_fails_loudly() {
        let mut app = MockApp::new();
        let out = run("select-text ambiguous", &mut app);
        assert!(!out.ok);
        assert!(
            out.log.iter().any(|line| line.contains("more than one")),
            "{:?}",
            out.log
        );
    }

    #[test]
    fn an_unknown_verb_reaches_app_step_and_fails_by_default() {
        let mut app = MockApp::new();
        let out = run("assert pane roster", &mut app);
        assert!(!out.ok);
        assert!(
            out.log.iter().any(|l| l.contains("unknown verb")),
            "{:?}",
            out.log
        );
    }
}
