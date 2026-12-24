use super::*;
use parley::{FontFeature, FontVariation, setting::Tag};

const FEATURES: &[u8] = include_bytes!(
    "../../../../tests/fixtures/wpt/tests/css/css-fonts/support/fonts/FontWithFancyFeatures.otf"
);
const INTER: &[u8] = include_bytes!(
    "../../../../tests/fixtures/wpt/tests/css/css-fonts/support/fonts/Inter-VF.subset.ttf"
);
const COLLECTION: &[u8] = include_bytes!(
    "../../../../tests/fixtures/wpt/tests/css/css-fonts/variations/resources/ahem.ttc"
);

fn request<'a>(family: &'a str, urls: &[&'a str]) -> FaceRequest<'a> {
    FaceRequest {
        family,
        sources: urls.iter().copied().map(FaceSource::Url).collect(),
        named_instance: None,
        declaration: FaceDeclaration::default(),
    }
}

fn covering<'a>(face: FaceRequest<'a>, ranges: &[(u32, u32)]) -> FaceRequest<'a> {
    FaceRequest {
        declaration: FaceDeclaration {
            coverage: Some(Coverage::new(ranges.iter().copied())),
            ..face.declaration
        },
        ..face
    }
}

fn ledger() -> FontLedger {
    FontLedger::over(FontSet::without_system_fonts())
}

fn holding(mut ledger: FontLedger, sources: &[(&str, &[u8])]) -> FontLedger {
    for (url, file) in sources {
        assert!(ledger.set_source((*url).to_owned(), file.to_vec()));
    }
    ledger
}

fn build(ledger: &FontLedger, faces: &[FaceRequest<'_>]) -> FontSet {
    ledger.build(faces.iter().cloned())
}

fn shape(fonts: &mut FontSet, text: &str, families: &str) -> ShapedRun {
    RunShaper::new().shape(fonts, text, &style(families))
}

fn files(run: &ShapedRun) -> Vec<&[u8]> {
    run.glyphs
        .iter()
        .map(|glyph| run.fonts[glyph.font].data.data.data())
        .collect()
}

#[test]
fn the_ledger_builds_faces_from_held_sources() {
    let mut ledger = holding(ledger(), &[("a.ttf", AHEM)]);
    assert!(!ledger.set_source("a.ttf".into(), AHEM.to_vec()));
    assert_eq!(
        ledger.replace_generics([("serif".to_owned(), vec![0])]),
        Err(GenericFontError::InvalidFont)
    );
    assert_eq!(
        ledger.replace_generics([("serif".to_owned(), AHEM.to_vec())]),
        Ok(true)
    );
    let mut fonts = build(&ledger, &[request("Claimed", &["missing.ttf", "a.ttf"])]);
    assert_eq!(shape(&mut fonts, "X", "Claimed").advance, 10.0);
    assert_eq!(shape(&mut fonts, "X", "serif").advance, 10.0);
}

#[test]
fn a_source_no_rule_names_gives_no_family() {
    let ledger = holding(ledger(), &[("a.ttf", AHEM)]);
    assert!(
        shape(&mut build(&ledger, &[]), "X", "Ahem")
            .fonts
            .is_empty()
    );
    let mut claimed = build(&ledger, &[request("Claimed", &["a.ttf"])]);
    assert!(shape(&mut claimed, "X", "Ahem").fonts.is_empty());
}

#[test]
fn installed_files_are_known_by_the_names_inside_them() {
    let mut ledger = ledger();
    assert!(ledger.install("host/0".to_owned(), AHEM.to_vec()));
    assert!(!ledger.install("host/0".to_owned(), AHEM.to_vec()));
    assert_eq!(shape(&mut build(&ledger, &[]), "X", "Ahem").advance, 10.0);
    let local = FaceRequest {
        sources: vec![FaceSource::Local("Ahem")],
        ..request("Alias", &[])
    };
    assert_eq!(
        shape(&mut build(&ledger, &[local]), "X", "Alias").advance,
        10.0
    );
    assert!(ledger.replace_installed([]));
    assert!(
        shape(&mut build(&ledger, &[]), "X", "Ahem")
            .fonts
            .is_empty()
    );
}

#[test]
fn a_file_that_no_rule_names_any_more_is_let_go() {
    let mut ledger = holding(ledger().on_demand(), &[("a.ttf", AHEM), ("b.ttf", AHEM)]);
    ledger.set_missing("c.ttf#Bold");
    ledger.retain_sources(|url| url == "a.ttf");
    assert!(ledger.source("a.ttf").is_some());
    assert!(ledger.source("b.ttf").is_none());
    let mut fonts = build(&ledger, &[request("Again", &["c.ttf"])]);
    shape(&mut fonts, "X", "Again");
    assert_eq!(fonts.wanted_sources(), ["c.ttf"].into());
}

#[test]
fn a_face_uses_the_first_source_that_holds_a_font() {
    let ledger = holding(
        ledger(),
        &[
            ("broken.woff2", b"wOF2 not a font"),
            ("empty.ttf", b""),
            ("gentium.woff", GENTIUM),
            ("spare.ttf", AHEM),
        ],
    );
    let urls = ["broken.woff2", "empty.ttf", "gentium.woff", "spare.ttf"];
    let mut fonts = build(&ledger, &[request("Listed", &urls)]);
    let run = shape(&mut fonts, "x", "Listed");
    assert_eq!(run.fonts.len(), 1);
    assert!(run.advance < 10.0, "{}", run.advance);
}

#[test]
fn declared_traits_choose_between_faces_of_one_family() {
    let mut fonts = FontSet::without_system_fonts();
    for (bytes, weight, slope) in [
        (AHEM, Some(400.0), None),
        (CANVAS, Some(700.0), None),
        (GENTIUM, None, Some(FaceSlope::Italic)),
    ] {
        let declaration = FaceDeclaration {
            weight: weight.map(Span::at),
            style: slope,
            ..FaceDeclaration::default()
        };
        assert!(fonts.register_face(bytes.to_vec(), "Family", declaration));
    }
    let gentium = normalized_font_bytes(GENTIUM.to_vec()).unwrap();
    for (weight, italic, expected) in [
        (400.0, false, AHEM),
        (700.0, false, CANVAS),
        (400.0, true, &gentium[..]),
    ] {
        let wanted = RunStyle {
            weight,
            italic,
            ..style("Family")
        };
        let run = RunShaper::new().shape(&mut fonts, "D", &wanted);
        assert!(
            run.fonts[0].data.data.data() == expected,
            "{weight} {italic}"
        );
    }
}

#[test]
fn a_family_split_over_files_takes_each_character_from_its_file() {
    let ledger = holding(ledger(), &[("a.ttf", AHEM), ("c.ttf", CANVAS)]);
    let faces = [
        covering(request("Split", &["a.ttf"]), &[(0x41, 0x43)]),
        covering(request("Split", &["c.ttf"]), &[(0x44, 0x46), (0x20, 0x20)]),
    ];
    let run = shape(&mut build(&ledger, &faces), "ADB", "Split");
    assert_eq!(files(&run), [AHEM, CANVAS, AHEM]);
    let reversed = [faces[1].clone(), faces[0].clone()];
    let run = shape(&mut build(&ledger, &reversed), "ADB", "Split");
    assert_eq!(files(&run), [AHEM, CANVAS, AHEM]);
}

#[test]
fn only_the_faces_that_text_needs_are_wanted() {
    let mut ledger = ledger().on_demand();
    let faces = [
        covering(request("Split", &["latin.ttf"]), &[(0x41, 0x5a)]),
        covering(request("Split", &["greek.ttf"]), &[(0x391, 0x3a9)]),
        request("Other", &["other.ttf"]),
    ];
    let mut fonts = build(&ledger, &faces);
    assert!(fonts.wanted_sources().is_empty());
    shape(&mut fonts.clone(), "123", "Split");
    assert!(fonts.wanted_sources().is_empty());
    let waiting = shape(&mut fonts.clone(), "X", "Split");
    assert!(waiting.fonts.is_empty());
    let wanted = fonts.wanted_sources().into_iter().collect::<Vec<_>>();
    assert_eq!(wanted, ["latin.ttf"]);

    assert!(ledger.set_source("latin.ttf".into(), AHEM.to_vec()));
    let mut fonts = build(&ledger, &faces);
    assert_eq!(files(&shape(&mut fonts, "X", "Split")), [AHEM]);
    assert!(fonts.wanted_sources().is_empty());
}

#[test]
fn a_face_asks_for_its_next_source_when_one_fails() {
    let mut ledger = holding(ledger().on_demand(), &[("held.ttf", AHEM)]);
    let faces = [request(
        "Listed",
        &["first.woff2", "second.ttf", "held.ttf"],
    )];
    for wanted in ["first.woff2", "second.ttf"] {
        let mut fonts = build(&ledger, &faces);
        assert!(shape(&mut fonts, "X", "Listed").fonts.is_empty());
        assert_eq!(
            fonts.wanted_sources().into_iter().collect::<Vec<_>>(),
            [wanted]
        );
        assert!(ledger.set_missing(wanted));
        assert!(!ledger.set_missing(wanted));
    }
    let mut fonts = build(&ledger, &faces);
    assert_eq!(files(&shape(&mut fonts, "X", "Listed")), [AHEM]);
    assert!(ledger.set_source("first.woff2".into(), CANVAS.to_vec()));
    assert_eq!(
        files(&shape(&mut build(&ledger, &faces), "D", "Listed")),
        [CANVAS]
    );
}

#[test]
fn a_declared_family_hides_an_installed_one_of_its_name() {
    let mut installed = FontSet::without_system_fonts();
    assert!(installed.register_bytes(AHEM.to_vec()));
    let ledger = FontLedger::over(installed);
    let mut fonts = ledger.build([request("ahem", &["missing.ttf"])]);
    assert!(shape(&mut fonts, "X", "Ahem").fonts.is_empty());
}

#[test]
fn local_sources_name_one_installed_face() {
    let mut installed = FontSet::without_system_fonts();
    assert!(installed.register_bytes(AHEM.to_vec()));
    assert!(installed.register_bytes(INTER.to_vec()));
    let ledger = FontLedger::over(installed);
    for (name, found) in [
        ("AHEM", true),
        ("Ahem Bold", false),
        ("Ahe", false),
        ("", false),
    ] {
        let face = FaceRequest {
            sources: vec![FaceSource::Local(name)],
            ..request("Mine", &[])
        };
        let mut fonts = ledger.build([face]);
        assert_eq!(
            shape(&mut fonts, "X", "Mine").fonts.len(),
            usize::from(found),
            "{name}"
        );
    }
}

#[test]
fn a_rebuild_keeps_the_fonts_it_unpacked() {
    let mut ledger = holding(ledger(), &[("g.woff", GENTIUM)]);
    let first = [request("Gentium", &["g.woff"])];
    let id = |fonts: &mut FontSet| shape(fonts, "x", "Gentium").fonts[0].data.data.id();
    let before = id(&mut build(&ledger, &first));
    assert!(ledger.set_source("a.ttf".into(), AHEM.to_vec()));
    let both = [first[0].clone(), request("Ahem", &["a.ttf"])];
    assert_eq!(id(&mut build(&ledger, &both)), before);
    let sources = [
        ("g.woff".to_owned(), GENTIUM.to_vec()),
        ("c.ttf".to_owned(), CANVAS.to_vec()),
    ];
    assert!(ledger.replace_sources(sources.clone()));
    assert!(!ledger.replace_sources(sources));
    assert_eq!(id(&mut build(&ledger, &first)), before);
    assert!(ledger.replace_sources([("g.woff".to_owned(), GENTIUM.to_vec())]));
}

#[test]
fn a_fragment_picks_a_font_of_a_collection() {
    let ledger = holding(ledger(), &[("ahem.ttc", COLLECTION)]);
    let names = skrifa::raw::FileRef::new(COLLECTION)
        .unwrap()
        .fonts()
        .map(|font| {
            use skrifa::{MetadataProvider, string::StringId};
            let font = font.unwrap();
            let name = font.localized_strings(StringId::POSTSCRIPT_NAME);
            name.english_or_first().unwrap().chars().collect::<String>()
        })
        .collect::<Vec<_>>();
    assert!(names.len() > 1, "{names:?}");
    for (index, name) in names.iter().enumerate() {
        let url = format!("ahem.ttc#{name}");
        let mut fonts = build(&ledger, &[request("Picked", &[&url])]);
        let run = shape(&mut fonts, "X", "Picked");
        let first = names.iter().position(|other| other == name);
        assert_eq!(
            Some(run.fonts[0].data.index as usize),
            first,
            "{index} {name}"
        );
    }
    let picked = |url| {
        let run = shape(
            &mut build(&ledger, &[request("Picked", &[url])]),
            "X",
            "Picked",
        );
        run.fonts.first().map(|font| font.data.index)
    };
    assert_eq!(picked("ahem.ttc"), Some(0));
    assert_eq!(picked("ahem.ttc#"), Some(0));
    assert_eq!(picked("ahem.ttc#none"), None);
}

#[test]
fn a_face_carries_its_size_and_line_metrics() {
    let mut fonts = FontSet::without_system_fonts();
    let declaration = FaceDeclaration {
        size_adjust: 0.5,
        ascent: Some(1.2),
        line_gap: Some(0.4),
        ..FaceDeclaration::default()
    };
    assert!(fonts.register_face(AHEM.to_vec(), "Half", declaration));
    let run = shape(&mut fonts, "XX", "Half");
    assert_eq!((run.advance, run.fonts[0].size), (10.0, 5.0));
    assert_eq!(
        (run.metrics.font_ascent, run.metrics.font_descent),
        (6.0, 1.0)
    );
}

#[test]
fn sizes_past_any_layout_stay_finite() {
    for (size_adjust, override_) in [(1.0, 3e36), (1e18, 1e18), (3e36, 0.0)] {
        let mut fonts = FontSet::without_system_fonts();
        let declaration = FaceDeclaration {
            size_adjust,
            ascent: Some(override_),
            descent: Some(override_),
            line_gap: Some(override_),
            ..FaceDeclaration::default()
        };
        assert!(fonts.register_face(AHEM.to_vec(), "Huge", declaration));
        let huge = RunStyle {
            size: 200.0,
            ..style("Huge")
        };
        let run = RunShaper::new().shape(&mut fonts, "XX", &huge);
        let metrics = RunShaper::new().metrics(&mut fonts, &huge);
        for length in [
            run.advance,
            run.metrics.font_ascent,
            run.metrics.font_descent,
            metrics.font_ascent,
            metrics.font_descent,
        ] {
            assert!(length.is_finite(), "{size_adjust} {override_}: {length}");
        }
    }
}

#[test]
fn the_first_available_font_has_to_offer_a_space() {
    let ledger = holding(ledger().on_demand(), &[("a.ttf", AHEM)]);
    let faces = [
        covering(request("Letters", &["letters.ttf"]), &[(0x41, 0x5a)]),
        covering(request("Spaced", &["spaced.ttf"]), &[(0x20, 0x20)]),
        request("Held", &["a.ttf"]),
    ];
    let mut fonts = build(&ledger, &faces);
    let metrics = RunShaper::new().metrics(&mut fonts, &style("Letters, Spaced, Held"));
    assert_eq!(metrics.font_ascent, 8.0);
    assert_eq!(
        fonts.wanted_sources().into_iter().collect::<Vec<_>>(),
        ["spaced.ttf"]
    );
}

#[test]
fn features_and_variations_belong_to_their_face() {
    let mut fonts = FontSet::without_system_fonts();
    let plain = FaceDeclaration::default();
    let featured = FaceDeclaration {
        features: [FontFeature::new(Tag::new(b"smcp"), 1)].into(),
        ..plain.clone()
    };
    assert!(fonts.register_face(FEATURES.to_vec(), "Plain", plain.clone()));
    assert!(fonts.register_face(FEATURES.to_vec(), "Featured", featured));
    let text = ('A'..='Z').chain('a'..='z').collect::<String>();
    let glyphs = |fonts: &mut FontSet, family: &str| {
        let run = shape(fonts, &text, family);
        run.glyphs.iter().map(|glyph| glyph.id).collect::<Vec<_>>()
    };
    let changed = glyphs(&mut fonts, "Featured");
    assert_ne!(changed, glyphs(&mut fonts, "Plain"));
    let off = [FaceFeature {
        tag: *b"smcp",
        value: 0,
    }];
    let refused = RunStyle {
        features: &off,
        ..style("Featured")
    };
    let run = RunShaper::new().shape(&mut fonts, &text, &refused);
    let refused = run.glyphs.iter().map(|glyph| glyph.id).collect::<Vec<_>>();
    assert_eq!(refused, glyphs(&mut fonts, "Plain"));

    let heavy = FaceDeclaration {
        variations: [FontVariation::new(Tag::new(b"wght"), 900.0)].into(),
        ..plain.clone()
    };
    assert!(fonts.register_face(INTER.to_vec(), "Varied", plain));
    assert!(fonts.register_face(INTER.to_vec(), "Heavy", heavy));
    let coordinates = |fonts: &mut FontSet, family: &str, weight: f32| {
        let style = RunStyle {
            weight,
            ..style(family)
        };
        let run = RunShaper::new().shape(fonts, "A", &style);
        run.fonts[0].coords.to_vec()
    };
    let bold = coordinates(&mut fonts, "Varied", 900.0);
    assert!(bold.iter().any(|coordinate| *coordinate != 0), "{bold:?}");
    assert_ne!(coordinates(&mut fonts, "Varied", 400.0), bold);
    assert_eq!(coordinates(&mut fonts, "Heavy", 400.0), bold);
}

#[test]
fn a_named_instance_sets_its_axes() {
    use skrifa::{FontRef, MetadataProvider};
    let font = FontRef::new(INTER).unwrap();
    let instances = font
        .named_instances()
        .iter()
        .map(|instance| {
            let name = font.localized_strings(instance.subfamily_name_id());
            let name = name
                .english_or_first()
                .map(|name| name.chars().collect::<String>());
            (name, instance.user_coords().collect::<Vec<_>>())
        })
        .collect::<Vec<_>>();
    let ledger = holding(ledger(), &[("inter.ttf", INTER)]);
    for (name, coordinates) in &instances {
        let Some(name) = name else { continue };
        let face = FaceRequest {
            named_instance: Some(name),
            ..request("Named", &["inter.ttf"])
        };
        let run = shape(&mut build(&ledger, &[face]), "A", "Named");
        let axes = font.axes();
        let settings = axes
            .iter()
            .map(|axis| axis.tag())
            .zip(coordinates.iter().copied());
        let location = axes.location(settings);
        let mut expected = location
            .coords()
            .iter()
            .map(|c| c.to_bits())
            .collect::<Vec<_>>();
        let mut applied = run.fonts[0].coords.to_vec();
        for coordinates in [&mut expected, &mut applied] {
            coordinates.resize(axes.len(), 0);
        }
        assert_eq!(applied, expected, "{name}");
    }
}
