use chrono::{Datelike, Local, TimeZone, Timelike, Utc};

use super::boa::Given;

const DAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
const MONTHS: [&str; 12] = [
    "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
];

pub(super) struct Clock {
    here: Moment,
    greenwich: Moment,
}

#[derive(Clone, Copy)]
pub(super) struct Moment {
    pub(super) weekday: u32,
    pub(super) day: u32,
    pub(super) month: u32,
    pub(super) year: u32,
    pub(super) hour: u32,
    pub(super) minute: u32,
    pub(super) second: u32,
}

impl Clock {
    pub(super) fn now() -> Self {
        let now = Utc::now();
        Self::of(Moment::of(&now.with_timezone(&Local)), Moment::of(&now))
    }

    pub(super) fn of(here: Moment, greenwich: Moment) -> Self {
        Self { here, greenwich }
    }

    fn read<'a>(&self, given: &'a [Given]) -> (&'a [Given], Moment) {
        match given.split_last() {
            Some((Given::Text(last), rest)) if last.eq_ignore_ascii_case("GMT") => {
                (rest, self.greenwich)
            },
            _ => (given, self.here),
        }
    }
}

impl Moment {
    fn of<Z: TimeZone>(time: &chrono::DateTime<Z>) -> Self {
        Self {
            weekday: time.weekday().num_days_from_sunday(),
            day: time.day(),
            month: time.month0(),
            year: time.year_ce().1,
            hour: time.hour(),
            minute: time.minute(),
            second: time.second(),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Date {
    year: Option<u32>,
    month: Option<u32>,
    day: Option<u32>,
}

pub(super) fn weekdays(given: &[Given], clock: &Clock) -> Result<bool, String> {
    let (given, now) = clock.read(given);
    let days = given
        .iter()
        .map(|given| match given {
            Given::Text(name) => place(&DAYS, name),
            Given::Number(_) => None,
        })
        .collect::<Option<Vec<_>>>();
    match days.as_deref() {
        Some([day]) => Ok(now.weekday == *day),
        Some([from, to]) => Ok(is_between(from, &now.weekday, to)),
        _ => Err("weekdayRange takes one or two of SUN to SAT".to_owned()),
    }
}

pub(super) fn dates(given: &[Given], clock: &Clock) -> Result<bool, String> {
    let wrong = || "dateRange takes days, months and years, once or from and to".to_owned();
    let (given, now) = clock.read(given);
    if given.is_empty() || (given.len() > 1 && given.len() % 2 == 1) {
        return Err(wrong());
    }
    let (from, to) = match given.len() {
        1 => (given, given),
        length => given.split_at(length / 2),
    };
    let (from, to) = (date(from).ok_or_else(wrong)?, date(to).ok_or_else(wrong)?);
    let today = Date {
        year: from.year.map(|_| now.year),
        month: from.month.map(|_| now.month),
        day: from.day.map(|_| now.day),
    };
    let fields = |date: &Date| {
        (
            date.year.is_some(),
            date.month.is_some(),
            date.day.is_some(),
        )
    };
    match fields(&from) == fields(&to) {
        true => Ok(is_between(&from, &today, &to)),
        false => Err(wrong()),
    }
}

fn date(given: &[Given]) -> Option<Date> {
    let mut date = Date::default();
    for given in given {
        let (field, value) = match given {
            Given::Text(name) => match place(&MONTHS, name) {
                Some(month) => (&mut date.month, month),
                None => number_field(&mut date, name.trim().parse().ok()?),
            },
            Given::Number(number) => number_field(&mut date, whole(*number)?),
        };
        if field.replace(value).is_some() {
            return None;
        }
    }
    Some(date)
}

fn number_field(date: &mut Date, number: u32) -> (&mut Option<u32>, u32) {
    match number {
        ..=31 => (&mut date.day, number),
        _ => (&mut date.year, number),
    }
}

pub(super) fn hours(given: &[Given], clock: &Clock) -> Result<bool, String> {
    let (given, now) = clock.read(given);
    let read = given
        .iter()
        .map(|given| match given {
            Given::Number(number) => whole(*number),
            Given::Text(text) => text.trim().parse().ok(),
        })
        .collect::<Option<Vec<_>>>();
    let now = [now.hour, now.minute, now.second];
    match read.as_deref() {
        Some([hour]) => Ok(now[0] == *hour),
        Some(both @ ([_, _] | [_, _, _, _] | [_, _, _, _, _, _])) => {
            let (from, to) = both.split_at(both.len() / 2);
            Ok(is_between(from, &now[..from.len()], to))
        },
        _ => Err("timeRange takes hours, minutes and seconds, from and to".to_owned()),
    }
}

fn is_between<T: PartialOrd + ?Sized>(from: &T, now: &T, to: &T) -> bool {
    match from <= to {
        true => from <= now && now <= to,
        false => from <= now || now <= to,
    }
}

fn place(names: &[&str], name: &str) -> Option<u32> {
    let found = names
        .iter()
        .position(|known| known.eq_ignore_ascii_case(name));
    found.and_then(|place| u32::try_from(place).ok())
}

fn whole(number: f64) -> Option<u32> {
    (number.fract() == 0.0 && (0.0..10_000.0).contains(&number)).then_some(number as u32)
}
