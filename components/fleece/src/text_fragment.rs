use crate::TextQuoteSelector;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextFragment {
    pub directive: String,
}

impl TextFragment {
    pub fn from_quote(quote: &TextQuoteSelector) -> Option<Self> {
        if quote.exact.is_empty() {
            return None;
        }

        let mut value = String::from(":~:text=");
        if !quote.prefix.is_empty() {
            value.push_str(&encode_term(&quote.prefix));
            value.push_str("-,");
        }
        value.push_str(&encode_term(&quote.exact));
        if !quote.suffix.is_empty() {
            value.push_str(",-");
            value.push_str(&encode_term(&quote.suffix));
        }
        Some(Self { directive: value })
    }
}

pub fn text_fragment(quote: &TextQuoteSelector) -> Option<TextFragment> {
    TextFragment::from_quote(quote)
}

fn encode_term(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'~') {
            encoded.push(*byte as char);
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            encoded.push('%');
            encoded.push(HEX[(byte >> 4) as usize] as char);
            encoded.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    encoded
}
