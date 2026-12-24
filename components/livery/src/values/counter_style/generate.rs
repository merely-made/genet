use unicode_segmentation::UnicodeSegmentation;

use super::{CounterStyle, CounterStyles, MAX_REPRESENTATION, System};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Bounds {
    Auto,
    Ranges(Vec<(i32, i32)>),
}

impl CounterStyle {
    fn covers(&self, value: i32) -> bool {
        match &self.range {
            Bounds::Ranges(ranges) => ranges
                .iter()
                .any(|(low, high)| (*low..=*high).contains(&value)),
            Bounds::Auto => match self.system {
                System::Cyclic | System::Numeric | System::Fixed(_) => true,
                System::Alphabetic | System::Symbolic => value >= 1,
                System::Additive => value >= 0,
                System::Algorithm(algorithm) => value >= 1 || !algorithm.is_ethiopic(),
            },
        }
    }

    fn uses_negative_sign(&self) -> bool {
        match self.system {
            System::Numeric | System::Alphabetic | System::Symbolic | System::Additive => true,
            System::Algorithm(algorithm) => !algorithm.is_ethiopic(),
            System::Cyclic | System::Fixed(_) => false,
        }
    }

    fn render(&self, value: i32) -> Option<String> {
        if !self.covers(value) {
            return None;
        }
        let magnitude = value.unsigned_abs();
        let symbols = &self.symbols;
        let mut text = match self.system {
            System::Cyclic => {
                let count = i64::try_from(symbols.len()).ok()?;
                let index = (i64::from(value) - 1).rem_euclid(count);
                symbols[usize::try_from(index).ok()?].clone()
            },
            System::Fixed(first) => {
                let index = i64::from(value) - i64::from(first);
                symbols.get(usize::try_from(index).ok()?)?.clone()
            },
            System::Numeric => positional(magnitude, symbols, false),
            System::Alphabetic if magnitude == 0 => return None,
            System::Alphabetic => positional(magnitude, symbols, true),
            System::Symbolic => {
                let index = (magnitude as usize).checked_sub(1)?;
                let repeat = index / symbols.len() + 1;
                repeated(&symbols[index % symbols.len()], repeat)?
            },
            System::Additive => additive(magnitude, &self.additive_symbols)?,
            System::Algorithm(algorithm) => algorithm.represent(magnitude, symbols)?,
        };
        let negative = value < 0 && self.uses_negative_sign();
        let (before, after) = if negative {
            (self.negative.0.as_str(), self.negative.1.as_str())
        } else {
            ("", "")
        };
        let (width, padding) = &self.pad;
        let used = [before, &text, after]
            .iter()
            .map(|part| part.graphemes(true).count())
            .sum::<usize>();
        if let Some(missing) = width.checked_sub(used).filter(|missing| *missing > 0) {
            text.insert_str(0, &repeated(padding, missing)?);
        }
        Some(format!("{before}{text}{after}"))
    }
}

pub(super) fn representation(
    styles: &CounterStyles,
    style: &CounterStyle,
    value: i32,
) -> String {
    let mut style = style;
    let mut visited = Vec::new();
    loop {
        if let Some(text) = style.render(value) {
            return text;
        }
        if visited.contains(&style.fallback.as_str()) {
            return value.to_string();
        }
        visited.push(style.fallback.as_str());
        style = styles.get(&style.fallback);
    }
}

fn repeated(symbol: &str, count: usize) -> Option<String> {
    (count <= MAX_REPRESENTATION).then(|| symbol.repeat(count))
}

fn positional(mut value: u32, symbols: &[String], bijective: bool) -> String {
    let base = symbols.len() as u32;
    let mut digits = Vec::new();
    loop {
        if bijective {
            value -= 1;
        }
        digits.push(symbols[(value % base) as usize].as_str());
        value /= base;
        if value == 0 {
            break;
        }
    }
    digits.reverse();
    digits.concat()
}

fn additive(value: u32, symbols: &[(i32, String)]) -> Option<String> {
    if value == 0 {
        return symbols
            .iter()
            .find(|(weight, _)| *weight == 0)
            .map(|(_, symbol)| symbol.clone());
    }
    let mut rest = value;
    let mut out = String::new();
    let mut length = 0;
    for (weight, symbol) in symbols {
        let weight = weight.unsigned_abs();
        if weight == 0 || weight > rest {
            continue;
        }
        let count = (rest / weight) as usize;
        length += count;
        if length > MAX_REPRESENTATION {
            return None;
        }
        out.push_str(&symbol.repeat(count));
        rest %= weight;
        if rest == 0 {
            return Some(out);
        }
    }
    None
}
