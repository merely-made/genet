#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Algorithm {
    ChineseInformal,
    ChineseFormal,
    Ethiopic,
}

impl Algorithm {
    pub(super) fn for_predefined(name: &str) -> Option<Self> {
        match name {
            "simp-chinese-informal" | "trad-chinese-informal" => Some(Self::ChineseInformal),
            "simp-chinese-formal" | "trad-chinese-formal" => Some(Self::ChineseFormal),
            "ethiopic-numeric" => Some(Self::Ethiopic),
            _ => None,
        }
    }

    pub(super) fn is_ethiopic(self) -> bool {
        self == Self::Ethiopic
    }

    pub(super) fn represent(self, value: u32, symbols: &[String]) -> Option<String> {
        match self {
            Self::ChineseInformal => chinese(value, symbols, true),
            Self::ChineseFormal => chinese(value, symbols, false),
            Self::Ethiopic => ethiopic(value, symbols),
        }
    }
}

fn chinese(value: u32, symbols: &[String], informal: bool) -> Option<String> {
    if value > 9999 {
        return None;
    }
    let zero = symbols.first()?;
    if value == 0 {
        return Some(zero.clone());
    }
    let mut out = String::new();
    let mut pending_zero = false;
    for place in (0..4).rev() {
        let digit = value / 10_u32.pow(place) % 10;
        if digit == 0 {
            pending_zero = !out.is_empty();
            continue;
        }
        if std::mem::take(&mut pending_zero) {
            out.push_str(zero);
        }
        if !(informal && place == 1 && (10..20).contains(&value)) {
            out.push_str(symbols.get(digit as usize)?);
        }
        if place > 0 {
            out.push_str(symbols.get(9 + place as usize)?);
        }
    }
    Some(out)
}

fn ethiopic(value: u32, symbols: &[String]) -> Option<String> {
    let (units, rest) = symbols.split_at_checked(9)?;
    let (tens, separators) = rest.split_at_checked(9)?;
    let [hundred, ten_thousand] = separators else {
        return None;
    };
    if value == 1 {
        return units.first().cloned();
    }
    let groups = (0..5)
        .map(|index| value / 100_u32.pow(index) % 100)
        .collect::<Vec<_>>();
    let leading = groups.iter().rposition(|group| *group != 0)?;
    let mut out = String::new();
    for index in (0..=leading).rev() {
        let group = groups[index] as usize;
        let odd = index % 2 == 1;
        if group != 0 && !(group == 1 && (index == leading || odd)) {
            if group >= 10 {
                out.push_str(&tens[group / 10 - 1]);
            }
            if group % 10 != 0 {
                out.push_str(&units[group % 10 - 1]);
            }
        }
        if odd && group != 0 {
            out.push_str(hundred);
        } else if !odd && index != 0 {
            out.push_str(ten_thousand);
        }
    }
    Some(out)
}
