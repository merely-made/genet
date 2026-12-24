//! Uses a control the way a person does: only when exactly one fits, and only when it is there to
//! be used. A step that can't be done yet tries again with the next frame, for as many frames as
//! the script's patience lasts, and then says what was in the way.
use crate::locator::{below, describe, outline};
use crate::{Automatable, Locator, SemanticNode, SemanticTarget};

/// A control that fits a locator, with what has to be known before it is used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Control {
    pub surface: &'static str,
    pub target: SemanticTarget,
    pub disabled: bool,
    pub read_only: bool,
    pub takes_text: bool,
    pub focused: bool,
    /// As a script would name it.
    pub said: String,
}

/// How a control stands for someone who is about to use it. Places are in the window's coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Standing {
    /// Where all of it is painted.
    pub painted: Option<[f32; 4]>,
    /// The part of it that can be seen.
    pub seen: Option<[f32; 4]>,
    /// Where the pointer goes for it.
    pub point: (f32, f32),
    /// Why nobody can use it, whatever it says of itself.
    pub kept_away: Option<String>,
    /// What the pointer would meet at that point instead.
    pub covered_by: Option<String>,
}

/// What a script asks for the way assistive technology does, without pointer or key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SemanticRequest {
    Click,
    Focus,
    Expand,
    Collapse,
    Increment,
    Decrement,
    ShowContextMenu,
    ScrollIntoView,
    SetValue(String),
}

impl SemanticRequest {
    const PLAIN: [(&str, Self); 8] = [
        ("click", Self::Click),
        ("focus", Self::Focus),
        ("expand", Self::Expand),
        ("collapse", Self::Collapse),
        ("increment", Self::Increment),
        ("decrement", Self::Decrement),
        ("show-context-menu", Self::ShowContextMenu),
        ("scroll-into-view", Self::ScrollIntoView),
    ];

    pub(crate) fn name(&self) -> &'static str {
        let mut plain = Self::PLAIN.iter();
        plain
            .find(|(_, request)| request == self)
            .map_or("set-value", |(name, _)| *name)
    }

    fn named(name: &str) -> Option<Self> {
        let mut plain = Self::PLAIN.iter();
        plain
            .find(|(known, _)| *known == name)
            .map(|(_, request)| request.clone())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Use {
    Click,
    Hover,
    Fill(String),
    Request(SemanticRequest),
    /// How many there have to be.
    Expect(usize),
}

/// A step that uses a control, and how far it has come.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Attempt {
    act: Use,
    locator: Locator,
    frames: u32,
    /// Where the control was painted a frame ago.
    painted: Option<[f32; 4]>,
    brought: bool,
    /// Whether the field has been pressed and gets its text next.
    pressed: bool,
    /// What has been asked for something and hasn't answered yet.
    asked: Option<String>,
    why: String,
}

pub(crate) enum Tried {
    Done(String),
    /// Not yet: this is why.
    Waits,
}

impl Attempt {
    fn new(act: Use, locator: Locator) -> Self {
        Self {
            act,
            locator,
            frames: 0,
            painted: None,
            brought: false,
            pressed: false,
            asked: None,
            why: String::new(),
        }
    }

    /// Reads a step, or gives back None for one that isn't of this kind.
    pub(crate) fn parse(verb: &str, rest: &str) -> Option<Result<Self, String>> {
        Some(match verb {
            "click" => whole(rest).map(|locator| Self::new(Use::Click, locator)),
            "fill" => fill(rest).map(|(locator, text)| Self::new(Use::Fill(text), locator)),
            "request" => request(rest),
            "expect" => expect(rest),
            // An app can have a verb `hover` of its own.
            "hover" => {
                return whole(rest)
                    .ok()
                    .map(|locator| Ok(Self::new(Use::Hover, locator)));
            },
            _ => return None,
        })
    }

    pub(crate) fn frames(&self) -> u32 {
        self.frames
    }

    /// What the script reads when the step couldn't be done.
    pub(crate) fn failure(&self) -> String {
        let Self {
            act,
            locator,
            why,
            frames,
            ..
        } = self;
        let asked = match act {
            Use::Click => format!("click {locator}"),
            Use::Hover => format!("hover {locator}"),
            Use::Fill(_) => format!("fill {locator}"),
            Use::Request(request) => format!("request {} {locator}", request.name()),
            Use::Expect(0) => format!("expect no {locator}"),
            Use::Expect(1) => format!("expect {locator}"),
            Use::Expect(count) => format!("expect {count} {locator}"),
        };
        format!("{asked}: {why} ({frames} frames)")
    }

    /// Tries once, in one frame.
    pub(crate) fn go(&mut self, app: &mut impl Automatable) -> Tried {
        self.frames += 1;
        match self.try_now(app) {
            Ok(done) => Tried::Done(done),
            Err(why) => {
                self.why = why;
                Tried::Waits
            },
        }
    }

    fn answered(&mut self, app: &mut impl Automatable) -> Result<String, String> {
        let said = self.asked.take().unwrap_or_default();
        match app.answer() {
            Some(answer) => answer.map(|()| said),
            None => {
                self.asked = Some(said);
                Err("nobody has answered yet".into())
            },
        }
    }

    fn try_now(&mut self, app: &mut impl Automatable) -> Result<String, String> {
        if self.asked.is_some() {
            return self.answered(app);
        }
        let found = find(app, &self.locator)?;
        if let Use::Expect(wanted) = self.act {
            return match found.fits.len() {
                fits if fits == wanted => Ok(format!("found {fits} {}", self.locator)),
                _ => Err(found.unlike(wanted)),
            };
        }
        let [control] = &found.fits[..] else {
            return Err(found.unlike(1));
        };
        let said = &control.said;
        if let Use::Request(request) = &self.act {
            app.request(control, request)?;
            self.asked = Some(format!("requested {} of {said}", request.name()));
            return self.answered(app);
        }
        if self.pressed {
            let Use::Fill(text) = &self.act else {
                unreachable!("only a field is pressed first");
            };
            if !control.focused {
                return Err(format!("{said} didn't take the focus when it was pressed"));
            }
            app.type_over(text)?;
            return Ok(format!("filled {said}"));
        }
        let (x, y) = self.ready(app, control)?;
        app.moved(x, y);
        if self.act == Use::Hover {
            return Ok(format!("pointed at {said}"));
        }
        app.press(x, y);
        app.release(x, y);
        if matches!(self.act, Use::Fill(_)) {
            self.pressed = true;
            return Err("the text didn't get into it".into());
        }
        Ok(format!("clicked {said}"))
    }

    /// Where to press, when nothing speaks against it.
    fn ready(
        &mut self,
        app: &mut impl Automatable,
        control: &Control,
    ) -> Result<(f32, f32), String> {
        let standing = app.standing(control);
        let has_size = |rect: &[f32; 4]| rect[2] > 0.0 && rect[3] > 0.0;
        let painted = standing.painted.filter(has_size);
        let before = std::mem::replace(&mut self.painted, painted);
        if let Some(why) = standing.kept_away {
            return Err(why);
        }
        let Some(painted) = painted else {
            return Err("it has no size on the page".into());
        };
        let seen = standing.seen.filter(has_size);
        if seen != Some(painted) && !std::mem::replace(&mut self.brought, true) {
            app.bring_into_view(control);
            return Err("it isn't in view".into());
        }
        if seen.is_none() {
            return Err("it isn't in view, and doesn't come into view by scrolling".into());
        }
        if before != Some(painted) {
            return Err("it is moving".into());
        }
        if control.disabled {
            return Err("it is disabled".into());
        }
        if matches!(self.act, Use::Fill(_)) {
            if !control.takes_text {
                return Err("it takes no text".into());
            }
            if control.read_only {
                return Err("it can only be read".into());
            }
        }
        match standing.covered_by {
            Some(cover) => Err(format!("it is covered by {cover}")),
            None => Ok(standing.point),
        }
    }
}

/// A locator with nothing behind it.
pub(crate) fn whole(text: &str) -> Result<Locator, String> {
    match Locator::parse(text)? {
        (locator, "") => Ok(locator),
        (_, rest) => Err(format!("{rest:?} is left over after the control")),
    }
}

fn fill(text: &str) -> Result<(Locator, String), String> {
    let (locator, rest) = Locator::parse(text)?;
    match rest.strip_prefix("with") {
        Some("") => Ok((locator, String::new())),
        Some(text) if text.starts_with(' ') => Ok((locator, text[1..].to_owned())),
        // What stands there instead may be the text, which no report holds.
        _ => Err("the control wants 'with' and the text after it".into()),
    }
}

fn request(text: &str) -> Result<Attempt, String> {
    let (name, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    if name == "set-value" {
        let (locator, value) = fill(rest)?;
        return Ok(Attempt::new(
            Use::Request(SemanticRequest::SetValue(value)),
            locator,
        ));
    }
    let request = SemanticRequest::named(name)
        .ok_or_else(|| format!("{name:?} is nothing that can be requested"))?;
    Ok(Attempt::new(Use::Request(request), whole(rest)?))
}

fn expect(text: &str) -> Result<Attempt, String> {
    let (first, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let (count, control) = match (first, first.parse()) {
        ("no", _) => (0, rest),
        (_, Ok(count)) => (count, rest),
        _ => (1, text),
    };
    Ok(Attempt::new(Use::Expect(count), whole(control)?))
}

/// What a look at the surfaces found.
struct Found {
    fits: Vec<Control>,
    /// What comes closest, the best first.
    near: Vec<(u32, String)>,
}

impl Found {
    fn unlike(&self, wanted: usize) -> String {
        const SHOWN: usize = 6;
        fn list<'a>(all: impl ExactSizeIterator<Item = &'a str>) -> String {
            let more = all.len().saturating_sub(SHOWN);
            let mut shown = all.take(SHOWN).collect::<Vec<_>>().join(", ");
            if more > 0 {
                shown += &format!(" and {more} more");
            }
            shown
        }
        let fits = list(self.fits.iter().map(|control| control.said.as_str()));
        let near = list(self.near.iter().map(|(_, said)| said.as_str()));
        match (self.fits.len(), wanted) {
            (0, _) if near.is_empty() => "nothing fits".into(),
            (0, _) => format!("nothing fits; there is {near}"),
            (1, 0) => format!("{fits} is there"),
            (count, _) => format!("{count} fit: {fits}"),
        }
    }
}

fn find(app: &impl Automatable, locator: &Locator) -> Result<Found, String> {
    let surfaces = app.with_surfaces(|surfaces| {
        let names = surfaces.iter().map(|surface| surface.name);
        names.collect::<Vec<_>>()
    });
    let wanted = |name: &&str| {
        locator
            .surface
            .as_deref()
            .is_none_or(|wanted| wanted == *name)
    };
    let mut found = Found {
        fits: Vec::new(),
        near: Vec::new(),
    };
    let mut asked = 0;
    for surface in surfaces.into_iter().filter(wanted) {
        let looked = app.read_published(surface, |nodes| look(surface, nodes, locator, &mut found));
        looked.ok_or_else(|| format!("{surface} doesn't say what is published of it"))?;
        asked += 1;
    }
    if asked == 0 {
        let name = locator.surface.as_deref().unwrap_or("any");
        return Err(format!("there is no surface {name:?}"));
    }
    found.near.sort_by_key(|(near, _)| std::cmp::Reverse(*near));
    Ok(found)
}

fn look(surface: &'static str, nodes: &[SemanticNode<'_>], locator: &Locator, found: &mut Found) {
    let fits = locator.all(nodes);
    if fits.is_empty() {
        let near = (0..nodes.len()).map(|at| (locator.nearness(nodes, at), at));
        let near = near.filter(|(near, _)| *near > 0);
        found
            .near
            .extend(near.map(|(near, at)| (near, describe(nodes, at))));
    }
    found.fits.extend(fits.into_iter().map(|at| {
        let SemanticNode { target, state, .. } = nodes[at];
        Control {
            surface,
            target,
            disabled: state.disabled,
            read_only: state.read_only,
            takes_text: state.takes_text,
            focused: state.focused,
            said: describe(nodes, at),
        }
    }));
}

/// What is published, or what lies in the one control that fits.
pub(crate) fn outlined(
    app: &impl Automatable,
    within: Option<&Locator>,
) -> Result<Vec<String>, String> {
    if let Some(locator) = within {
        let control = one(app, locator)?;
        let lines = app.read_published(control.surface, |nodes| {
            let at = locator.all(nodes);
            let inside = at.first().map(|at| *at..=at + below(nodes, *at).count());
            inside.map(|inside| outline(&nodes[inside]))
        });
        return Ok(lines.flatten().unwrap_or_default());
    }
    let mut lines = Vec::new();
    for surface in app.with_surfaces(|all| all.iter().map(|one| one.name).collect::<Vec<_>>()) {
        lines.push(format!("surface:{surface}"));
        lines.extend(app.read_published(surface, outline).unwrap_or_default());
    }
    Ok(lines)
}

/// The one control that fits.
pub(crate) fn one(app: &impl Automatable, locator: &Locator) -> Result<Control, String> {
    let mut found = find(app, locator)?;
    match found.fits.len() {
        1 => Ok(found.fits.remove(0)),
        _ => Err(found.unlike(1)),
    }
}
