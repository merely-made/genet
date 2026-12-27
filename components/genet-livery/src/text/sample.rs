use std::sync::Mutex;

use livery::cascade::{DeclaredValue, parse_declaration_block};

use super::paragraph::AtomicPlace;
use super::shape_input::ShapeInput;
use super::*;

pub(super) const WBR: char = '%';
const ATOMIC: char = '#';
const COLLAPSED: char = '_';

pub(super) struct Sample {
    pub(super) text: String,
    pub(super) spans: Vec<SourceSpan<usize>>,
    pub(super) style: ComputedValues,
    inline_styles: HashMap<usize, ComputedValues>,
    atomics: Vec<(usize, Vec<usize>)>,
    wraps_after_space: Vec<usize>,
}

pub(super) fn styled(parent: &ComputedValues, css: &str) -> ComputedValues {
    let mut style = ComputedValues::for_child(parent);
    let block = parse_declaration_block(css);
    assert!(block.errors.is_empty(), "{css}: {:?}", block.errors);
    for declaration in block.declarations {
        let DeclaredValue::Value(value) = declaration.value else {
            panic!("{css} holds more than plain values");
        };
        style
            .set(declaration.property, value)
            .expect("a value of its property");
    }
    style
}

impl Sample {
    pub(super) fn new(root: &str, elements: &[&str], content: &str) -> Self {
        let mut sample = Self {
            text: String::new(),
            spans: Vec::new(),
            style: styled(&ComputedValues::default(), root),
            inline_styles: HashMap::new(),
            atomics: Vec::new(),
            wraps_after_space: Vec::new(),
        };
        let mut owners = Vec::new();
        for character in content.chars() {
            match character {
                '{' => {
                    let id = sample.inline_styles.len();
                    let style = styled(sample.style_of(&owners), elements[id]);
                    sample.inline_styles.insert(id, style);
                    owners.push(id);
                },
                '}' => {
                    owners.pop().expect("an open element");
                },
                ATOMIC => sample.atomics.push((sample.text.len(), owners.clone())),
                COLLAPSED if sample.style_of(&owners).text_wrap_mode == TextWrapMode::Wrap => {
                    sample.wraps_after_space.push(sample.text.len());
                },
                COLLAPSED => {},
                WBR => sample.push('\u{200b}', &owners, SpanKind::Opportunity(usize::MAX)),
                character => sample.push(character, &owners, SpanKind::Text),
            }
        }
        assert!(owners.is_empty() && sample.inline_styles.len() == elements.len());
        sample
    }

    fn style_of(&self, owners: &[usize]) -> &ComputedValues {
        owners
            .last()
            .map_or(&self.style, |id| &self.inline_styles[id])
    }

    fn push(&mut self, character: char, owners: &[usize], kind: SpanKind<usize>) {
        let start = self.text.len();
        self.text.push(character);
        let end = self.text.len();
        match self.spans.last_mut() {
            Some(span) if span.owners == owners && span.kind == kind => span.range.end = end,
            _ => {
                let style = self.style_of(owners).clone();
                self.spans.push(SourceSpan {
                    first_letter: false,
                    kind,
                    source: Some(owners.last().copied().unwrap_or(usize::MAX)),
                    owners: owners.to_vec(),
                    style,
                    range: start..end,
                });
            },
        }
    }

    pub(super) fn facts(&self) -> ParagraphFacts {
        let atomics = self
            .atomics
            .iter()
            .map(|(index, owners)| AtomicPlace {
                index: *index,
                owners,
            })
            .collect::<Vec<_>>();
        Paragraph {
            text: &self.text,
            spans: &self.spans,
            inline_styles: &self.inline_styles,
            style: &self.style,
            quirks: false,
        }
        .facts(&atomics, &self.wraps_after_space, &Mutex::default())
    }

    pub(super) fn shape_input(&self) -> ShapeInput {
        let cuts = self.atomics.iter().map(|(index, _)| *index);
        ShapeInput::of(&self.text, &self.spans, cuts, &self.style)
    }

    pub(super) fn with_marks(
        content: &str,
        mut before_text: impl FnMut(usize) -> Option<char>,
        mut before_atomic: impl FnMut(usize) -> Option<char>,
    ) -> String {
        let mut marked = String::new();
        let mut index = 0;
        let mut atomics = 0..;
        for character in content.chars() {
            match character {
                '{' | '}' | COLLAPSED => {},
                ATOMIC => marked.extend(before_atomic(atomics.next().expect("a number"))),
                character => {
                    marked.extend(before_text(index));
                    index += if character == WBR {
                        '\u{200b}'.len_utf8()
                    } else {
                        character.len_utf8()
                    };
                },
            }
            marked.push(character);
        }
        marked.extend(before_text(index));
        marked
    }
}
