use super::forms::{InputType, can_be_chosen, is_checked};
use super::{ElementState, ancestors, attribute, descendants, has, html_name, whole_number};
use crate::LayoutDom;

/// A form control whose look its document alone cannot give, with what it has to show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FormControl {
    Button,
    CheckBox(Tick),
    Switch {
        on: bool,
    },
    Radio {
        on: bool,
    },
    /// How far along its track the thumb is, from 0 to 1.
    Slider(f32),
    File,
    ColorWell,
    Moment,
    DropDown,
    ListBox {
        rows: u32,
    },
    /// How much is done, from 0 to 1, when that is known.
    Progress(Option<f32>),
    Meter {
        at: f32,
        level: MeterLevel,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tick {
    Off,
    On,
    Mixed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MeterLevel {
    Good,
    Fair,
    Poor,
}

impl FormControl {
    pub fn of<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> Option<Self> {
        let name = html_name(dom, id)?;
        match name {
            "input" => Self::of_input(dom, id),
            "select" => {
                let several = has(dom, id, "multiple");
                let size = attribute(dom, id, "size").and_then(whole_number);
                let rows = size.filter(|rows| *rows > 0);
                Some(match rows.unwrap_or(if several { 4 } else { 1 }) {
                    1 if !several => Self::DropDown,
                    rows => Self::ListBox { rows },
                })
            },
            "progress" => {
                let max = number(dom, id, "max")
                    .filter(|max| *max > 0.0)
                    .unwrap_or(1.0);
                let done = has(dom, id, "value")
                    .then(|| number(dom, id, "value").unwrap_or(0.0).clamp(0.0, max) / max);
                Some(Self::Progress(done.map(|done| done as f32)))
            },
            "meter" => Some(Self::of_meter(dom, id)),
            _ => None,
        }
    }

    fn of_input<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> Option<Self> {
        let on = is_checked(dom, id, "input");
        Some(match InputType::of(dom, id).name() {
            "button" | "submit" | "reset" => Self::Button,
            "checkbox" if has(dom, id, "switch") => Self::Switch { on },
            "checkbox" => Self::CheckBox(match on {
                _ if ElementState::Indeterminate.holds(dom, id) => Tick::Mixed,
                true => Tick::On,
                false => Tick::Off,
            }),
            "radio" => Self::Radio { on },
            "range" => {
                let min = number(dom, id, "min").unwrap_or(0.0);
                let max = number(dom, id, "max").unwrap_or(100.0).max(min);
                let value = parse_number(&value(dom, id)).unwrap_or((min + max) / 2.0);
                Self::Slider(share(value, min, max))
            },
            "file" => Self::File,
            "color" => Self::ColorWell,
            "date" | "month" | "week" | "time" | "datetime-local" => Self::Moment,
            _ => return None,
        })
    }

    fn of_meter<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> Self {
        let read = |name| number(dom, id, name);
        let min = read("min").unwrap_or(0.0);
        let max = read("max").unwrap_or(1.0).max(min);
        let low = read("low").unwrap_or(min).clamp(min, max);
        let high = read("high").unwrap_or(max).clamp(low, max);
        let best = read("optimum").unwrap_or((min + max) / 2.0).clamp(min, max);
        let value = read("value").unwrap_or(0.0).clamp(min, max);
        let part = |at: f64| match at {
            at if at < low => 0i32,
            at if at > high => 2,
            _ => 1,
        };
        let level = match (part(best) - part(value)).abs() {
            0 => MeterLevel::Good,
            1 => MeterLevel::Fair,
            _ => MeterLevel::Poor,
        };
        Self::Meter {
            at: share(value, min, max),
            level,
        }
    }

    /// Whether the control shows something of its own in place of its children.
    pub fn hides_children(self) -> bool {
        matches!(
            self,
            Self::DropDown | Self::Progress(_) | Self::Meter { .. }
        )
    }
}

/// The text that a control shows inside its box, when it isn't one that a person types into.
pub fn control_label<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> Option<String> {
    match FormControl::of(dom, id)? {
        FormControl::Button => Some(match attribute(dom, id, "value") {
            Some(value) => value.to_owned(),
            None => match InputType::of(dom, id).name() {
                "submit" => "Submit".to_owned(),
                "reset" => "Reset".to_owned(),
                _ => String::new(),
            },
        }),
        FormControl::File => {
            let value = value(dom, id);
            let file = value.rsplit(['\\', '/']).next().unwrap_or_default();
            Some(match file {
                "" => "Choose file: no file chosen".to_owned(),
                file => format!("Choose file: {file}"),
            })
        },
        FormControl::Moment => Some(match value(dom, id) {
            value if !value.is_empty() => value.replace('T', " "),
            _ => match InputType::of(dom, id).name() {
                "date" => "yyyy-mm-dd",
                "month" => "yyyy-mm",
                "week" => "yyyy-Www",
                "time" => "--:--",
                _ => "yyyy-mm-dd --:--",
            }
            .to_owned(),
        }),
        FormControl::DropDown => Some(
            chosen_option(dom, id)
                .map(|option| option_label(dom, option))
                .unwrap_or_default(),
        ),
        _ => None,
    }
}

/// The options of a `select`, in the order of the document.
pub fn select_options<D: LayoutDom + ?Sized>(
    dom: &D,
    select: D::NodeId,
) -> impl Iterator<Item = D::NodeId> {
    descendants(dom, select).filter(move |&id| {
        html_name(dom, id) == Some("option")
            && ancestors(dom, id)
                .take_while(|at| *at != select)
                .all(|at| !matches!(html_name(dom, at), Some("select" | "option" | "datalist")))
    })
}

fn chosen_option<D: LayoutDom + ?Sized>(dom: &D, select: D::NodeId) -> Option<D::NodeId> {
    let options: Vec<_> = select_options(dom, select).collect();
    let is_chosen = |id: &&D::NodeId| is_checked(dom, **id, "option");
    if options
        .iter()
        .any(|id| dom.option_selected_state(*id).is_some())
    {
        return options.iter().find(is_chosen).copied();
    }
    let can_be = |id: &&D::NodeId| can_be_chosen(dom, **id);
    let chosen = options.iter().rfind(is_chosen);
    chosen.or_else(|| options.iter().find(can_be)).copied()
}

/// What an `option` or `optgroup` is called.
pub fn option_label<D: LayoutDom + ?Sized>(dom: &D, option: D::NodeId) -> String {
    let written = attribute(dom, option, "label").filter(|label| !label.is_empty());
    if let Some(label) = written {
        return label.to_owned();
    }
    let mut text = String::new();
    for id in descendants(dom, option) {
        let in_script = || dom.parent(id).and_then(|at| html_name(dom, at)) == Some("script");
        if dom.kind(id).is_text() && !in_script() {
            text.push_str(dom.text(id).unwrap_or_default());
        }
    }
    let words = text.split(|c: char| c.is_ascii_whitespace());
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// The colour that a colour well holds, as red, green and blue.
pub fn color_well<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> [u8; 3] {
    let value = value(dom, id);
    let is_color =
        |digits: &&str| digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    let digits = value.strip_prefix('#').filter(is_color);
    let packed = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok());
    let [_, red, green, blue] = packed.unwrap_or(0).to_be_bytes();
    [red, green, blue]
}

fn value<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId) -> String {
    match dom.form_control_state(id) {
        Some(state) => state.value,
        None => attribute(dom, id, "value").unwrap_or_default().to_owned(),
    }
}

fn share(value: f64, min: f64, max: f64) -> f32 {
    if max > min {
        ((value.clamp(min, max) - min) / (max - min)) as f32
    } else {
        0.0
    }
}

fn number<D: LayoutDom + ?Sized>(dom: &D, id: D::NodeId, name: &str) -> Option<f64> {
    parse_number(attribute(dom, id, name)?)
}

/// The rules for parsing floating-point number values.
fn parse_number(text: &str) -> Option<f64> {
    let text = text.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let digits = |from: usize| {
        let rest = text.as_bytes().iter().skip(from);
        from + rest.take_while(|byte| byte.is_ascii_digit()).count()
    };
    let start = usize::from(text.starts_with(['-', '+']));
    let whole = digits(start);
    let mut end = whole;
    if text[end..].starts_with('.') && digits(end + 1) > end + 1 {
        end = digits(end + 1);
    }
    if end == start {
        return None;
    }
    if text[end..].starts_with(['e', 'E']) {
        let sign = end + 1 + usize::from(text[end + 1..].starts_with(['-', '+']));
        if digits(sign) > sign {
            end = digits(sign);
        }
    }
    let number: f64 = text[..end].parse().ok()?;
    number.is_finite().then_some(number)
}
