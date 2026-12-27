use super::*;

const BOX: char = '\u{fffc}';

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Before {
    Nothing,
    Space(TextWrapMode),
    Content(char),
}

pub(super) fn append_inline_text(
    target: &mut String,
    source: &str,
    style: &ComputedValues,
    before: Before,
) {
    let mut text = String::with_capacity(source.len());
    for_each_unit(
        source,
        style.white_space_collapse,
        before,
        |character, _| {
            text.push(character);
        },
    );
    target.push_str(&transform_text(&text, style));
}

pub(super) fn for_each_unit(
    source: &str,
    collapse: WhiteSpaceCollapse,
    before: Before,
    mut emit: impl FnMut(char, Range<usize>),
) {
    use WhiteSpaceCollapse as Collapse;

    let mut keeps_space = matches!(before, Before::Content(_));
    let mut space: Option<Range<usize>> = None;
    for (start, character) in source.char_indices() {
        let bytes = start..start + character.len_utf8();
        match collapse {
            Collapse::Preserve | Collapse::BreakSpaces => {
                emit(if character == '\r' { ' ' } else { character }, bytes);
            },
            Collapse::PreserveSpaces if is_white_space(character) => emit(' ', bytes),
            Collapse::PreserveSpaces => emit(character, bytes),
            Collapse::Discard if is_white_space(character) => {},
            Collapse::PreserveBreaks if character == '\n' => {
                space = None;
                keeps_space = false;
                emit(character, bytes);
            },
            _ if is_white_space(character) => {
                space = Some(space.map_or(start, |space| space.start)..bytes.end);
            },
            _ => {
                let is_control = is_bidi_control(character);
                if let Some(space) = space.take()
                    && keeps_space
                {
                    emit(' ', space);
                    keeps_space = false;
                }
                keeps_space |= !is_control;
                emit(character, bytes);
            },
        }
    }
    if let Some(space) = space
        && keeps_space
    {
        emit(' ', space);
    }
}

pub(super) fn content_before<Id>(
    text: &str,
    spans: &[SourceSpan<Id>],
    last_box: Option<usize>,
) -> Before {
    let span = spans
        .iter()
        .rev()
        .find(|span| !matches!(span.kind, SpanKind::Opportunity(_)));
    let end = span.map_or(0, |span| span.range.end);
    if last_box.is_some_and(|index| index >= end) {
        return Before::Content(BOX);
    }
    let mut characters = text[..end].chars().rev();
    let Some(character) = characters.find(|character| !is_bidi_control(*character)) else {
        return Before::Nothing;
    };
    let collapsible = span
        .map(|span| &span.style)
        .filter(|style| collapses_spaces(style.white_space_collapse));
    match (character, collapsible) {
        ('\n', _) => Before::Nothing,
        (' ', Some(style)) => Before::Space(style.text_wrap_mode),
        _ => Before::Content(character),
    }
}

pub(super) fn starts_with_a_collapsible_space(source: &str, collapse: WhiteSpaceCollapse) -> bool {
    collapses_spaces(collapse) && source.starts_with(is_white_space)
}

fn collapses_spaces(collapse: WhiteSpaceCollapse) -> bool {
    matches!(
        collapse,
        WhiteSpaceCollapse::Collapse | WhiteSpaceCollapse::PreserveBreaks
    )
}

fn is_white_space(character: char) -> bool {
    matches!(character, '\t' | '\n' | '\r' | ' ')
}

fn is_bidi_control(character: char) -> bool {
    matches!(
        character,
        '\u{061c}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
    )
}

pub(super) fn drops_soft_hyphens(style: &ComputedValues) -> bool {
    style.hyphens == Hyphens::None || style.word_break == CssWordBreak::AutoPhrase
}

pub(super) fn is_css_whitespace(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\r' | '\u{c}')
}

pub(super) fn transform_text(source: &str, style: &ComputedValues) -> String {
    let without_soft_hyphens = if drops_soft_hyphens(style) {
        Cow::Owned(
            source
                .chars()
                .filter(|character| *character != '\u{00ad}')
                .collect(),
        )
    } else {
        Cow::Borrowed(source)
    };
    let mut transformed = match style.text_transform.case {
        TextTransformCase::None | TextTransformCase::MathAuto => without_soft_hyphens.into_owned(),
        TextTransformCase::Uppercase => without_soft_hyphens.to_uppercase(),
        TextTransformCase::Lowercase => without_soft_hyphens.to_lowercase(),
        TextTransformCase::Capitalize => capitalize_text(&without_soft_hyphens),
    };
    if style.text_transform.full_width {
        transformed = transformed.chars().map(full_width_character).collect();
    }
    if style.text_transform.full_size_kana {
        transformed = transformed.chars().map(full_size_kana_character).collect();
    }
    transformed
}

fn capitalize_text(source: &str) -> String {
    let mut output = String::with_capacity(source.len());
    let mut at_word_start = true;
    for character in source.chars() {
        let enclosed_alphanumeric = matches!(character, '\u{2460}'..='\u{24ff}');
        if character.is_alphanumeric() && !enclosed_alphanumeric {
            if at_word_start {
                output.extend(character.to_uppercase());
            } else {
                output.push(character);
            }
            at_word_start = false;
        } else {
            output.push(character);
            if character != '\'' && character != '\u{2019}' {
                at_word_start = true;
            }
        }
    }
    output
}

fn full_width_character(character: char) -> char {
    match character {
        ' ' => '\u{3000}',
        '!'..='~' => char::from_u32(character as u32 + 0xfee0).unwrap_or(character),
        _ => character,
    }
}

fn full_size_kana_character(character: char) -> char {
    match character {
        '\u{3041}' => '\u{3042}',
        '\u{3043}' => '\u{3044}',
        '\u{3045}' => '\u{3046}',
        '\u{3047}' => '\u{3048}',
        '\u{3049}' => '\u{304a}',
        '\u{3063}' => '\u{3064}',
        '\u{3083}' => '\u{3084}',
        '\u{3085}' => '\u{3086}',
        '\u{3087}' => '\u{3088}',
        '\u{308e}' => '\u{308f}',
        '\u{30a1}' => '\u{30a2}',
        '\u{30a3}' => '\u{30a4}',
        '\u{30a5}' => '\u{30a6}',
        '\u{30a7}' => '\u{30a8}',
        '\u{30a9}' => '\u{30aa}',
        '\u{30c3}' => '\u{30c4}',
        '\u{30e3}' => '\u{30e4}',
        '\u{30e5}' => '\u{30e6}',
        '\u{30e7}' => '\u{30e8}',
        '\u{30ee}' => '\u{30ef}',
        '\u{31f0}'..='\u{31ff}' => character,
        _ => character,
    }
}

#[cfg(test)]
mod tests;
