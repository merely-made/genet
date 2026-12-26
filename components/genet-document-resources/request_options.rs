use cssparser::{ParseError, Parser, Token};

const CROSS_ORIGIN: [&str; 2] = ["anonymous", "use-credentials"];
const REFERRER_POLICY: [&str; 8] = [
    "no-referrer",
    "no-referrer-when-downgrade",
    "same-origin",
    "origin",
    "strict-origin",
    "origin-when-cross-origin",
    "strict-origin-when-cross-origin",
    "unsafe-url",
];

/// Reads what may follow the quoted address in `url()`, up to the closing bracket. Gives the
/// options in their written order and what comes after the bracket.
pub(crate) fn read_to_bracket(input: &str) -> Option<(String, &str)> {
    let mut parser = Parser::new(input);
    let mut written: [Option<String>; 3] = Default::default();
    loop {
        match parser.next().ok()?.clone() {
            Token::CloseParenthesis => break,
            Token::Function(name) => {
                let place = match &*name.to_ascii_lowercase() {
                    "cross-origin" => 0,
                    "integrity" => 1,
                    "referrer-policy" => 2,
                    _ => return None,
                };
                let option = parser.parse_nested_block(|block| option_text(place, block));
                if written[place].replace(option.ok()?).is_some() {
                    return None;
                }
            },
            _ => return None,
        }
    }
    let options: Vec<_> = written.into_iter().flatten().collect();
    Some((options.join(" "), &input[parser.position().byte_index()..]))
}

fn option_text(place: usize, block: &mut Parser<'_>) -> Result<String, ParseError<()>> {
    if place == 1 {
        let mut text = "integrity(".to_owned();
        let hashes = block.expect_string()?;
        cssparser::serialize_string(hashes, &mut text).expect("a string takes every character");
        return Ok(text + ")");
    }
    let (name, known) = match place {
        0 => ("cross-origin", &CROSS_ORIGIN[..]),
        _ => ("referrer-policy", &REFERRER_POLICY[..]),
    };
    let given = block.expect_ident()?.clone();
    known
        .iter()
        .find(|keyword| given.eq_ignore_ascii_case(keyword))
        .map(|keyword| format!("{name}({keyword})"))
        .ok_or_else(|| ParseError::custom(()))
}
