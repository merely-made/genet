use std::collections::BTreeSet;

use livery::{PropertyId, ShorthandId};

const CONSUMED: &str = include_str!("../consumed_longhands.toml");

struct Consumed {
    name: String,
    consumers: String,
}

fn consumed_set() -> Vec<Consumed> {
    let table: toml::Table = CONSUMED.parse().expect("consumed_longhands.toml parses");
    let longhands = table
        .get("longhands")
        .and_then(|value| value.as_table())
        .expect("consumed_longhands.toml has a [longhands] table");
    let mut entries: Vec<Consumed> = longhands
        .values()
        .map(|entry| {
            let entry = entry.as_table().expect("each entry is a table");
            Consumed {
                name: entry
                    .get("name")
                    .and_then(|value| value.as_str())
                    .expect("entry has a name")
                    .to_owned(),
                consumers: entry
                    .get("consumers")
                    .and_then(|value| value.as_str())
                    .expect("entry has consumers")
                    .to_owned(),
            }
        })
        .collect();
    entries.sort_by(|left, right| left.name.cmp(&right.name));
    entries
}

fn is_covered(name: &str) -> bool {
    PropertyId::from_css_name(name).is_some() || ShorthandId::from_css_name(name).is_some()
}

fn partial_properties() -> Vec<(&'static str, &'static str)> {
    PropertyId::ALL
        .iter()
        .filter_map(|id| {
            let metadata = id.metadata();
            metadata.partial.map(|note| (metadata.name, note))
        })
        .collect()
}

#[test]
fn partial_properties_declare_the_subset_they_build() {
    for (name, note) in partial_properties() {
        assert!(
            note.len() > 20,
            "{name} is partial but its note does not say what is built",
        );
    }
}

#[test]
fn the_historical_consumed_set_has_129_longhands() {
    let consumed = consumed_set();
    let declared = {
        let table: toml::Table = CONSUMED.parse().expect("parses");
        assert_eq!(
            table["meta"]["status"].as_str(),
            Some("historical-baseline"),
            "this fixed table must not claim to enumerate current runtime readers",
        );
        table["meta"]["count"]
            .as_integer()
            .expect("meta.count is an integer") as usize
    };
    assert_eq!(
        consumed.len(),
        declared,
        "consumed_longhands.toml lists {} names but meta.count says {declared}",
        consumed.len(),
    );
    assert_eq!(
        consumed.len(),
        129,
        "the original audit plus later bounded additions records 129 names",
    );
    let unique: BTreeSet<&str> = consumed.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(unique.len(), consumed.len(), "duplicate consumed names");
    for entry in &consumed {
        assert!(
            entry.consumers.chars().all(|ch| "LRCA ".contains(ch)),
            "{}: unknown consumer surface {:?}",
            entry.name,
            entry.consumers,
        );
    }
}

const MAX_REMAINING: usize = 27;

#[test]
fn f0_historical_consumed_longhands_still_resolve() {
    let consumed = consumed_set();
    let missing: Vec<&Consumed> = consumed
        .iter()
        .filter(|entry| !is_covered(&entry.name))
        .collect();
    let resolved = consumed.len() - missing.len();

    let mut report = format!(
        "F0 historical consumed-set catalog resolution: {resolved}/{} names resolve, {} remaining \
         (ratchet allows {MAX_REMAINING}).\n",
        consumed.len(),
        missing.len(),
    );
    let partial = partial_properties();
    if !partial.is_empty() {
        report.push_str(
            "  PARTIAL (parsed, semantics only partly built):
",
        );
        for (name, note) in &partial {
            let consumed_here = consumed.iter().any(|entry| entry.name == *name);
            report.push_str(&format!(
                "    {name}{} - {note}
",
                if consumed_here {
                    " [in the historical consumed set]"
                } else {
                    ""
                },
            ));
        }
    }
    let mut uncatalogued = Vec::new();
    for entry in &missing {
        match livery::unimplemented_longhand(&entry.name) {
            Some(known) => report.push_str(&format!(
                "  {} (group {}, consumers {})\n",
                entry.name, known.group, entry.consumers,
            )),
            None => uncatalogued.push(entry.name.as_str()),
        }
    }

    assert!(
        uncatalogued.is_empty(),
        "{report}\n  NOT IN THE CATALOG AT ALL (neither implemented nor \
         [[unimplemented]]): {}\n  Add catalog entries before anything else; \
         until then the census undercounts the work.",
        uncatalogued.join(", "),
    );

    assert!(
        missing.len() <= MAX_REMAINING,
        "{report}\nF0 REGRESSED: {} historical baseline names do not resolve, but the \
         ratchet allows {MAX_REMAINING}. A baseline name stopped resolving. \
         Fix it rather than raising MAX_REMAINING.\nThis is F0 of \
         docs/2026-07-24_livery_fullweb_cutover_and_servo_retirement_plan.md.",
        missing.len(),
    );

    if missing.len() < MAX_REMAINING {
        println!(
            "{report}\nF0 advanced: lower MAX_REMAINING in this file to {}.",
            missing.len(),
        );
    } else {
        println!("{report}");
    }
}

#[test]
fn the_historical_multicol_knockout_does_not_touch_the_baseline() {
    let consumed = consumed_set();
    for property in ["column-count", "column-width", "column-span"] {
        assert!(
            !consumed.iter().any(|entry| entry.name == property),
            "{property} was added to the historical F0 baseline; revisit the \
             D0 knockout or create a separate current-reader contract",
        );
    }
}
