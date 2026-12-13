// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cell::RefCell;

use crate::TokenizerResult;
use crate::tendril::StrTendril;
use crate::tokenizer::{SourceBuffer, SourceChunk, TokenSinkResult, TokenizerOpts};

use super::*;

#[derive(Default)]
struct Records(RefCell<Vec<(Token, TokenSource)>>);

impl TokenSink for Records {
    type Handle = ();

    fn adjusted_current_node_present_but_not_in_html_namespace(&self) -> bool {
        true
    }

    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        assert!(matches!(token, Token::EOFToken | Token::ParseError(_)));
        TokenSinkResult::Continue
    }

    fn process_token_with_source(
        &self,
        token: Token,
        _: u64,
        source: TokenSource,
    ) -> TokenSinkResult<()> {
        self.0.borrow_mut().push((token, source));
        TokenSinkResult::Continue
    }
}

fn feed(
    tokenizer: &Tokenizer<Records>,
    input: &SourceBuffer,
    text: &str,
    primary_base: Option<usize>,
) {
    input.push_back(SourceChunk {
        text: StrTendril::from(text),
        primary_base,
    });
    assert!(matches!(
        tokenizer.feed_source(input),
        TokenizerResult::Done
    ));
}

#[test]
fn tracks_tags_attributes_duplicates_references_and_comments() {
    let tokenizer = Tokenizer::new(Records::default(), TokenizerOpts::default());
    let input = SourceBuffer::default();
    let text = "<X A='' flag data-v=foo A='duplicate'>&amp;</X><!--end-->";
    for (offset, ch) in text.char_indices() {
        let mut buffer = [0; 4];
        feed(
            &tokenizer,
            &input,
            ch.encode_utf8(&mut buffer),
            Some(offset),
        );
    }
    tokenizer.end_source(&input);
    let tokens = tokenizer.sink.0.borrow();
    let (Token::TagToken(first), tag) = &tokens[0] else {
        panic!("start tag")
    };
    let slice = |range: Option<Range<usize>>| range.map(|range| &text[range]).unwrap_or("(none)");
    assert_eq!(
        slice(tag.extent.clone()),
        "<X A='' flag data-v=foo A='duplicate'>"
    );
    assert_eq!(slice(tag.tag_name.clone()), "X");
    assert_eq!(first.attrs.len(), 3);
    assert_eq!(tag.attributes.len(), 4);
    assert_eq!(slice(tag.attributes[0].name.clone()), "A");
    assert_eq!(slice(tag.attributes[0].value.clone()), "");
    assert!(tag.attributes[1].value.is_none());
    assert_eq!(slice(tag.attributes[2].value.clone()), "foo");
    assert!(tag.attributes[3].dropped_duplicate);
    assert_eq!(slice(tag.attributes[3].value.clone()), "duplicate");
    assert!(tokens[1].1.character_reference);
    assert_eq!(slice(tokens[1].1.extent.clone()), "&amp;");
    assert_eq!(slice(tokens[2].1.extent.clone()), "</X>");
    assert_eq!(slice(tokens[3].1.extent.clone()), "<!--end-->");
}

#[test]
fn an_insertion_makes_a_mixed_tag_unmapped_but_keeps_following_primary_bytes() {
    let tokenizer = Tokenizer::new(Records::default(), TokenizerOpts::default());
    let input = SourceBuffer::default();
    feed(&tokenizer, &input, "<a", Some(0));
    feed(&tokenizer, &input, " title='written'", None);
    input.push_back(SourceChunk {
        text: ">tail".into(),
        primary_base: Some(2),
    });
    let reclaimed = input.pop_front().unwrap();
    assert_eq!(reclaimed.primary_base, Some(2));
    let (head, tail) = reclaimed.split_at(1);
    input.push_back(head);
    input.push_back(tail);
    assert!(matches!(
        tokenizer.feed_source(&input),
        TokenizerResult::Done
    ));
    tokenizer.end_source(&input);

    let tokens = tokenizer.sink.0.borrow();
    assert!(tokens[0].1.extent.is_none());
    assert!(tokens[0].1.attributes[0].name.is_none());
    assert_eq!(tokens[1].1.extent, Some(3..7));
}

#[test]
fn pending_prefixes_and_escapes_have_their_own_bytes() {
    use crate::tokenizer::states::RawKind::{Rawtext, Rcdata, ScriptData};
    for (state, text, raw) in [
        (State::Data, "2 < 8 <<é</", false),
        (State::RawData(Rcdata), "1 < 2 </bad! </", false),
        (State::RawData(Rawtext), "x</x> <é<", true),
        (State::RawData(ScriptData), "x < y </z! <!--a--><!<", true),
        (
            State::RawData(ScriptData),
            "<!--<script>--x</script>--></ab",
            true,
        ),
    ] {
        let tokenizer = Tokenizer::new(
            Records::default(),
            TokenizerOpts {
                initial_state: Some(state),
                ..Default::default()
            },
        );
        let input = SourceBuffer::default();
        for (offset, ch) in text.char_indices() {
            feed(&tokenizer, &input, &ch.to_string(), Some(offset));
        }
        tokenizer.end_source(&input);
        let mut offset = 0;
        for (token, source) in tokenizer.sink.0.borrow().iter() {
            let Token::CharacterTokens(value) = token else {
                continue;
            };
            let end = offset + value.len();
            assert_eq!(source.extent, Some(offset..end), "{text}: {value:?}");
            assert_eq!(&text[offset..end], &value[..]);
            assert_eq!(source.raw_text, raw, "{text}: {value:?}");
            offset = end;
        }
        assert_eq!(offset, text.len(), "{text}");
    }
}

#[test]
fn fallback_across_inserted_lookahead_keeps_primary_prefix_only() {
    let tokenizer = Tokenizer::new(Records::default(), TokenizerOpts::default());
    let input = SourceBuffer::default();
    feed(&tokenizer, &input, "<", Some(41));
    feed(&tokenizer, &input, " ", None);
    feed(&tokenizer, &input, "x", Some(42));
    tokenizer.end_source(&input);
    let tokens = tokenizer.sink.0.borrow();
    assert_eq!(tokens[0].1.extent, Some(41..42));
    assert_eq!(tokens[1].1.origin, TokenOrigin::Inserted);
    assert_eq!(tokens[2].1.extent, Some(42..43));
}

#[test]
fn cdata_excludes_delimiters_and_preserves_normalized_and_null_boundaries() {
    for end in ["]]>", ""] {
        let input = SourceBuffer::default();
        let tokenizer = Tokenizer::new(Records::default(), TokenizerOpts::default());
        let text = format!("<![CDATA[a\r\nb\0z\r\ny{end}");
        for (offset, ch) in text.char_indices() {
            feed(&tokenizer, &input, &ch.to_string(), Some(offset));
        }
        tokenizer.end_source(&input);
        let tokens = tokenizer.sink.0.borrow();
        let spans: Vec<_> = tokens
            .iter()
            .filter_map(|(token, source)| {
                matches!(token, Token::CharacterTokens(_) | Token::NullCharacterToken)
                    .then(|| source.extent.clone().unwrap())
            })
            .collect();
        assert_eq!(spans, vec![9..13, 13..14, 14..18]);
    }
}
