use layout_dom_api::{LayoutDom, LocalName};
use markup5ever::ns;

use crate::{NodeId, ScriptedDom};

const DAY: f64 = 86_400_000.0;
const WEEK: f64 = 7.0 * DAY;
const LAST_YEAR: f64 = 275_760.0;

/// How an input type turns its text into a number and back.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NumberKind {
    Number,
    Date,
    Month,
    Week,
    Time,
    LocalDateTime,
}

impl NumberKind {
    pub fn of(input_type: &str) -> Option<Self> {
        Some(match input_type {
            "number" | "range" => Self::Number,
            "date" => Self::Date,
            "month" => Self::Month,
            "week" => Self::Week,
            "time" => Self::Time,
            "datetime-local" => Self::LocalDateTime,
            _ => return None,
        })
    }

    pub fn has_date(self) -> bool {
        matches!(self, Self::Date | Self::Month | Self::Week | Self::Time)
    }

    fn step_unit(self) -> f64 {
        match self {
            Self::Number | Self::Month => 1.0,
            Self::Date => DAY,
            Self::Week => WEEK,
            Self::Time | Self::LocalDateTime => 1000.0,
        }
    }

    fn default_step(self) -> f64 {
        match self {
            Self::Time | Self::LocalDateTime => 60.0,
            _ => 1.0,
        }
    }

    fn default_base(self) -> f64 {
        match self {
            Self::Week => -3.0 * DAY,
            _ => 0.0,
        }
    }

    pub fn parse(self, text: &str) -> Option<f64> {
        use crate::forms_validation as read;
        match self {
            Self::Number => super::parse_html_float(text),
            Self::Date => read::date_days(text).map(|days| days * DAY),
            Self::Month => read::parse_month(text),
            Self::Week => read::week_monday_days(text).map(|days| days * DAY),
            Self::Time => read::parse_time_millis(text),
            Self::LocalDateTime => read::parse_datetime_millis(text),
        }
    }

    pub fn write(self, value: f64) -> String {
        match self {
            Self::Number => value.to_string(),
            Self::Date => date_text((value / DAY).floor()),
            Self::Month => month_text(value.floor()),
            Self::Week => week_text((value / DAY).floor()),
            Self::Time => time_text(value.rem_euclid(DAY)),
            Self::LocalDateTime => {
                let days = (value / DAY).floor();
                let date = date_text(days);
                if date.is_empty() {
                    return date;
                }
                format!("{date}T{}", time_text(value - days * DAY))
            },
        }
    }

    pub fn write_date(self, millis: f64) -> String {
        if self == Self::Month {
            let (year, month, _) = civil_from_days((millis / DAY).floor());
            return month_text((year - 1970.0) * 12.0 + f64::from(month) - 1.0);
        }
        self.write(millis)
    }

    fn date_of(self, value: f64) -> f64 {
        if self == Self::Month {
            let year = 1970.0 + (value / 12.0).floor();
            let month = value.rem_euclid(12.0) as u32 + 1;
            return crate::forms_validation::days_from_civil(year, month, 1) * DAY;
        }
        value
    }
}

fn civil_from_days(days: f64) -> (f64, u32, u32) {
    let shifted = days + 719_468.0;
    let era = (shifted / 146_097.0).floor();
    let day_of_era = shifted - era * 146_097.0;
    let year_of_era = ((day_of_era - (day_of_era / 1460.0).floor()
        + (day_of_era / 36_524.0).floor()
        - (day_of_era / 146_096.0).floor())
        / 365.0)
        .floor();
    let day_of_year = day_of_era
        - (365.0 * year_of_era + (year_of_era / 4.0).floor() - (year_of_era / 100.0).floor());
    let shifted_month = ((5.0 * day_of_year + 2.0) / 153.0).floor();
    let day = day_of_year - ((153.0 * shifted_month + 2.0) / 5.0).floor() + 1.0;
    let month = if shifted_month < 10.0 {
        shifted_month + 3.0
    } else {
        shifted_month - 9.0
    };
    let year = year_of_era + era * 400.0 + if month <= 2.0 { 1.0 } else { 0.0 };
    (year, month as u32, day as u32)
}

fn in_range(year: f64) -> bool {
    (1.0..=LAST_YEAR).contains(&year)
}

fn date_text(days: f64) -> String {
    let (year, month, day) = civil_from_days(days);
    if !in_range(year) {
        return String::new();
    }
    format!("{year:04}-{month:02}-{day:02}")
}

fn month_text(months: f64) -> String {
    let year = 1970.0 + (months / 12.0).floor();
    if !in_range(year) {
        return String::new();
    }
    format!("{year:04}-{:02}", months.rem_euclid(12.0) as u32 + 1)
}

fn week_text(days: f64) -> String {
    let thursday = days - (days + 3.0).rem_euclid(7.0) + 3.0;
    let (year, _, _) = civil_from_days(thursday);
    if !in_range(year) {
        return String::new();
    }
    let first = crate::forms_validation::days_from_civil(year, 1, 1);
    format!("{year:04}-W{:02}", ((thursday - first) / 7.0).floor() as u32 + 1)
}

fn time_text(millis: f64) -> String {
    let whole = millis.floor() as u64;
    let (hours, minutes) = (whole / 3_600_000, whole / 60_000 % 60);
    let (seconds, rest) = (whole / 1000 % 60, whole % 1000);
    let mut text = format!("{hours:02}:{minutes:02}");
    if seconds > 0 || rest > 0 {
        text.push_str(&format!(":{seconds:02}"));
    }
    if rest > 0 {
        text.push_str(format!(".{rest:03}").trim_end_matches('0'));
    }
    text
}

struct Steps {
    base: f64,
    step: f64,
}

impl Steps {
    fn place(&self, value: f64) -> f64 {
        let place = (value - self.base) / self.step;
        let nearest = place.round();
        if (place - nearest).abs() <= f64::EPSILON * place.abs().max(1.0) * 4.0 {
            nearest
        } else {
            place
        }
    }

    fn at(&self, place: f64) -> f64 {
        super::range_step_value(self.base, self.step, place)
    }
}

impl ScriptedDom {
    fn number_attribute(&self, id: NodeId, kind: NumberKind, name: &str) -> Option<f64> {
        kind.parse(self.attribute(id, &ns!(), &LocalName::from(name))?)
    }

    pub fn number_kind(&self, id: NodeId) -> Option<NumberKind> {
        if self.html_name(id) != Some("input") {
            return None;
        }
        NumberKind::of(&self.input_type_for_state(id))
    }

    pub fn control_number(&self, id: NodeId) -> Option<f64> {
        self.number_kind(id)?.parse(&self.form_control_value(id)?)
    }

    pub fn control_date(&self, id: NodeId) -> Option<f64> {
        let kind = self.number_kind(id)?;
        Some(kind.date_of(self.control_number(id)?))
    }

    fn steps(&self, id: NodeId, kind: NumberKind) -> Option<Steps> {
        let written = self.attribute(id, &ns!(), &LocalName::from("step"));
        if written.is_some_and(|step| step.eq_ignore_ascii_case("any")) {
            return None;
        }
        let step = written
            .and_then(super::parse_html_float)
            .filter(|step| *step > 0.0)
            .unwrap_or_else(|| kind.default_step());
        let base = self
            .number_attribute(id, kind, "min")
            .or_else(|| self.number_attribute(id, kind, "value"))
            .unwrap_or_else(|| kind.default_base());
        Some(Steps {
            base,
            step: step * kind.step_unit(),
        })
    }

    /// Moves the value of an input by `count` steps. False when its type has no steps.
    pub fn step_control(&mut self, id: NodeId, count: f64) -> bool {
        let Some(kind) = self.number_kind(id) else {
            return false;
        };
        let Some(steps) = self.steps(id, kind) else {
            return false;
        };
        let min = self.number_attribute(id, kind, "min").or_else(|| self.range_edge(id, 0.0));
        let max = self.number_attribute(id, kind, "max").or_else(|| self.range_edge(id, 100.0));
        let lowest = min.map(|min| steps.at(steps.place(min).ceil()));
        let highest = max.map(|max| steps.at(steps.place(max).floor()));
        if let (Some(min), Some(max)) = (min, max)
            && (min > max || lowest > highest || lowest.is_some_and(|lowest| lowest > max))
        {
            return true;
        }
        if count == 0.0 {
            return true;
        }
        let before = self.control_number(id).unwrap_or(0.0);
        let place = steps.place(before);
        let up = count > 0.0;
        let moved = if place == place.round() {
            place + count
        } else if up {
            place.ceil()
        } else {
            place.floor()
        };
        let mut value = steps.at(moved);
        if min.is_some_and(|min| value < min) {
            value = lowest.unwrap_or(value);
        }
        if max.is_some_and(|max| value > max) {
            value = highest.unwrap_or(value);
        }
        if (up && value < before) || (!up && value > before) {
            return true;
        }
        let text = kind.write(value);
        self.set_form_control_value(id, &text).is_ok()
    }

    fn range_edge(&self, id: NodeId, edge: f64) -> Option<f64> {
        (self.input_type_for_state(id) == "range").then_some(edge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use layout_dom_api::{LayoutDomMut, QualName};

    fn input(kind: &str, attributes: &[(&str, &str)]) -> (ScriptedDom, NodeId) {
        let mut dom = ScriptedDom::new();
        let name = |local: &str, ns| QualName::new(None, ns, LocalName::from(local));
        let node = dom.create_element(name("input", ns!(html)));
        dom.append_child(dom.document(), node);
        dom.set_attribute(node, name("type", ns!()), kind);
        for (key, value) in attributes {
            dom.set_attribute(node, name(key, ns!()), value);
        }
        (dom, node)
    }

    fn stepped(kind: &str, attributes: &[(&str, &str)], count: f64) -> String {
        let (mut dom, node) = input(kind, attributes);
        assert!(dom.step_control(node, count));
        dom.form_control_value(node).unwrap()
    }

    #[test]
    fn dates_and_times_come_back_as_they_went_in() {
        for (kind, text) in [
            (NumberKind::Date, "2026-12-26"),
            (NumberKind::Date, "0001-01-01"),
            (NumberKind::Date, "2024-02-29"),
            (NumberKind::Month, "1969-12"),
            (NumberKind::Week, "2020-W53"),
            (NumberKind::Week, "2026-W01"),
            (NumberKind::Time, "23:59:59.5"),
            (NumberKind::Time, "00:00"),
            (NumberKind::LocalDateTime, "1969-12-31T23:30"),
            (NumberKind::Number, "-0.25"),
        ] {
            assert_eq!(kind.write(kind.parse(text).unwrap()), text);
        }
        assert_eq!(NumberKind::Date.write(-1e18), "");
    }

    #[test]
    fn steps_keep_to_the_grid_and_the_edges() {
        assert_eq!(stepped("number", &[("value", "5")], 2.0), "7");
        assert_eq!(stepped("number", &[("value", "0.1"), ("step", "0.1")], 2.0), "0.3");
        assert_eq!(stepped("number", &[("min", "0"), ("value", "3"), ("step", "5")], 1.0), "5");
        assert_eq!(stepped("number", &[("min", "0"), ("value", "3"), ("step", "5")], -1.0), "0");
        assert_eq!(stepped("number", &[("max", "6"), ("value", "5")], 9.0), "6");
        assert_eq!(stepped("range", &[("value", "99"), ("step", "7")], 1.0), "99");
        assert_eq!(stepped("date", &[("value", "2024-02-28")], 2.0), "2024-03-01");
        assert_eq!(stepped("month", &[("value", "2026-12")], 1.0), "2027-01");
        assert_eq!(stepped("week", &[("value", "2020-W53")], 1.0), "2021-W01");
        assert_eq!(stepped("time", &[("value", "12:59")], 1.0), "13:00");
        let (mut dom, node) = input("number", &[("step", "any"), ("value", "1")]);
        assert!(!dom.step_control(node, 1.0));
        let (mut dom, node) = input("text", &[]);
        assert!(!dom.step_control(node, 1.0));
    }
}
