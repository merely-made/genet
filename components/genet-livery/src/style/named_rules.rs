use std::sync::Arc;

use genet_fonts::file_url;
use livery::media::Device;
use livery::stylesheet::{Conditional, FaceSource, FontFaceRule, Keyframes};
use livery::values::{CounterStyleRule, CounterStyles};

use super::StyleSet;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct NamedRules {
    font_faces: Vec<SheetRule<FontFaceRule>>,
    keyframes: Vec<SheetRule<SourcedKeyframes>>,
    counter_styles: Vec<SheetRule<CounterStyleRule>>,
    fixed_counter_styles: Option<Arc<CounterStyles>>,
}

#[derive(Clone, Debug, PartialEq)]
struct SheetRule<T> {
    /// The author sheet with the rule, `None` for the browser's own sheet.
    sheet: Option<usize>,
    entry: Conditional<T>,
}

#[derive(Clone, Debug, PartialEq)]
struct SourcedKeyframes {
    rule: Keyframes,
    source_url: Option<Arc<str>>,
}

impl NamedRules {
    pub(super) fn add_keyframes(
        &mut self,
        sheet: Option<usize>,
        rules: &[Conditional<Keyframes>],
        source_url: Option<&str>,
    ) {
        let source_url = source_url.map(Arc::<str>::from);
        let sourced = |rule| SourcedKeyframes {
            rule,
            source_url: source_url.clone(),
        };
        let entries = rules.iter().cloned().map(|entry| entry.map(&sourced));
        add(&mut self.keyframes, sheet, entries);
    }

    pub(super) fn add_font_faces(
        &mut self,
        sheet: Option<usize>,
        rules: impl IntoIterator<Item = Conditional<FontFaceRule>>,
    ) {
        add(&mut self.font_faces, sheet, rules);
    }

    pub(super) fn add_counter_styles(
        &mut self,
        sheet: Option<usize>,
        rules: &[Conditional<CounterStyleRule>],
    ) {
        add(&mut self.counter_styles, sheet, rules.iter().cloned());
    }

    /// Keeps the counter styles ready if the device can't change them.
    pub(super) fn finish(mut self, has_layers: bool) -> Self {
        let mut rules = self.counter_styles.iter().map(|rule| &rule.entry);
        let is_fixed = !has_layers && rules.clone().all(Conditional::is_unconditional);
        self.fixed_counter_styles =
            is_fixed.then(|| CounterStyles::with_rules(rules.by_ref().map(Conditional::rule)));
        self
    }
}

fn add<T>(
    rules: &mut Vec<SheetRule<T>>,
    sheet: Option<usize>,
    entries: impl IntoIterator<Item = Conditional<T>>,
) {
    let entries = entries.into_iter();
    rules.extend(entries.map(|entry| SheetRule { sheet, entry }));
}

impl StyleSet {
    pub fn font_faces(&self, device: &Device) -> impl Iterator<Item = &FontFaceRule> {
        self.in_force(&self.named.font_faces, device, |_| true)
    }

    pub fn names_font_file(&self, url: &str) -> bool {
        let file = file_url(url);
        self.named
            .font_faces
            .iter()
            .flat_map(|face| face.entry.rule().sources())
            .filter_map(FaceSource::url)
            .any(|named| file_url(named) == file)
    }

    pub fn counter_styles(&self, device: &Device) -> Arc<CounterStyles> {
        self.named.fixed_counter_styles.clone().unwrap_or_else(|| {
            CounterStyles::with_rules(self.in_force(&self.named.counter_styles, device, |_| true))
        })
    }

    pub(crate) fn keyframes(
        &self,
        name: &str,
        device: &Device,
    ) -> Option<(&Keyframes, Option<&str>)> {
        self.in_force(&self.named.keyframes, device, |keyframes| {
            keyframes.rule.name() == name
        })
        .next_back()
        .map(|entry| (&entry.rule, entry.source_url.as_deref()))
    }

    /// The rules that `wanted` picks and whose conditions hold, the one that wins last.
    fn in_force<'a, T>(
        &self,
        rules: &'a [SheetRule<T>],
        device: &Device,
        wanted: impl Fn(&T) -> bool,
    ) -> std::vec::IntoIter<&'a T> {
        let mut rules: Vec<_> = rules
            .iter()
            .filter(|rule| wanted(rule.entry.rule()) && rule.entry.applies(device))
            .collect();
        if rules.len() > 1 && self.has_layers() {
            let sheets = self.sheet_layers(device, |_| None);
            rules.sort_by_key(|rule| rule.sheet.map(|sheet| sheets[sheet].at(rule.entry.layer())));
        }
        let rules: Vec<_> = rules.into_iter().map(|rule| rule.entry.rule()).collect();
        rules.into_iter()
    }
}

#[derive(Clone, Debug, Default)]
pub struct ActiveFontFaces {
    rules: Vec<FontFaceRule>,
    followed: Option<(u64, Device)>,
}

impl ActiveFontFaces {
    pub fn follow(&mut self, styles: &StyleSet, device: &Device) -> bool {
        let current = Some((styles.generation(), *device));
        if self.followed == current {
            return false;
        }
        self.followed = current;
        if styles.font_faces(device).eq(&self.rules) {
            return false;
        }
        self.rules = styles.font_faces(device).cloned().collect();
        true
    }

    pub fn rules(&self) -> &[FontFaceRule] {
        &self.rules
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str = "
        @font-face { font-family: Always; src: url(a.ttf) }
        @media (min-width: 500px) {
            @font-face { font-family: Wide; src: url(b.ttf) }
            @keyframes move { from { left: 1px } }
            @counter-style stars { system: cyclic; symbols: '*'; suffix: '' }
        }
        @keyframes Move { from { left: 2px } }";

    fn families(faces: &ActiveFontFaces) -> Vec<&str> {
        faces.rules().iter().map(FontFaceRule::family).collect()
    }

    #[test]
    fn rules_that_define_a_name_follow_their_media_conditions() {
        let styles = StyleSet::parse("", &[SHEET]);
        let (narrow, wide) = (Device::screen(400.0, 300.0), Device::screen(600.0, 300.0));
        let style = "stars".parse().expect("a counter style name");
        let marker = |device| styles.counter_styles(device).marker(&style, 3);
        assert_eq!(marker(&wide).as_deref(), Some("*"));
        assert_ne!(marker(&narrow).as_deref(), Some("*"));
        assert!(styles.keyframes("move", &wide).is_some());
        assert!(styles.keyframes("move", &narrow).is_none());
        assert!(styles.keyframes("Move", &narrow).is_some());

        let mut faces = ActiveFontFaces::default();
        assert!(faces.follow(&styles, &narrow));
        assert_eq!(families(&faces), ["Always"]);
        assert!(!faces.follow(&styles, &narrow));
        assert!(!faces.follow(&styles, &Device::screen(450.0, 300.0)));
        assert!(faces.follow(&styles, &wide));
        assert_eq!(families(&faces), ["Always", "Wide"]);
    }

    #[test]
    fn a_later_layer_wins_between_rules_of_one_name() {
        let named = |name: &str| {
            let offset = name.len();
            format!(
                "@keyframes move {{ {offset}% {{ left: 1px }} }} \
                 @counter-style stars {{ system: cyclic; symbols: '{name}'; suffix: '' }} \
                 @font-face {{ font-family: {name}; src: url(a.ttf) }}"
            )
        };
        let layer = |name: &str| format!("@layer {name} {{ {} }}", named(name));
        let style = "stars".parse().expect("a counter style name");
        let order = "@media (min-width: 500px) { @layer aa, b; }";
        let sheets = [[order, &layer("b")].concat(), layer("aa")];
        let layered = StyleSet::parse("", &[&sheets[0], &sheets[1]]);
        let outside = StyleSet::parse("", &[&named("ccc"), &sheets[0], &sheets[1]]);
        for (styles, width, expected) in [
            (&layered, 400.0, vec!["b", "aa"]),
            (&layered, 600.0, vec!["aa", "b"]),
            (&outside, 600.0, vec!["aa", "b", "ccc"]),
        ] {
            let device = Device::screen(width, 300.0);
            let faces = styles.font_faces(&device).map(FontFaceRule::family);
            assert_eq!(faces.collect::<Vec<_>>(), expected);
            let winner = expected[expected.len() - 1];
            let marker = styles.counter_styles(&device).marker(&style, 1);
            assert_eq!(marker.as_deref(), Some(winner));
            let (keyframes, _) = styles.keyframes("move", &device).expect("keyframes");
            let (offset, _) = keyframes.steps()[0];
            assert_eq!((offset * 100.0).round(), winner.len() as f64);
        }
    }

    #[test]
    fn a_sheet_condition_covers_its_named_rules() {
        let screen = Device::screen(400.0, 300.0);
        for (media, count) in [("print", 0), ("screen", 1), ("(min-width: 500px)", 0)] {
            let sheet = genet_document_resources::ResolvedStylesheet {
                sheet_id: 1,
                owner: genet_document_resources::StylesheetOwner::Linked,
                owner_node: None,
                owner_version: 0,
                source_url: Some("https://example.test/a/site.css".to_owned()),
                requested_url: None,
                content_type: None,
                media: Some(media.to_owned()),
                imports: Vec::new(),
                import_parent: None,
                text: "@font-face { font-family: F; src: url(f.ttf) }".to_owned(),
                document_order: 0,
            };
            let styles = StyleSet::parse_resolved("", &[sheet]);
            assert_eq!(styles.font_faces(&screen).count(), count, "{media}");
        }
    }
}
