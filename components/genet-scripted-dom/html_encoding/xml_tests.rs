use layout_dom_api::LayoutDom;

use super::{HtmlDecodeOptions, decode_html_document};
use crate::ScriptedDom;

fn decode(bytes: &[u8], content_type: &str) -> (String, &'static str) {
    let decoded = decode_html_document(bytes, Some(content_type), HtmlDecodeOptions::default());
    (decoded.source, decoded.encoding.encoding.name())
}

fn utf16(text: &str, to_bytes: fn(u16) -> [u8; 2]) -> Vec<u8> {
    text.encode_utf16().flat_map(to_bytes).collect()
}

#[test]
fn xml_picks_its_encoding_from_the_mark_the_header_then_the_declaration() {
    let latin = b"<?xml version='1.0' encoding='iso-8859-1'?><r>\xE9</r>";
    let text = |encoding: &str| format!("<?xml version='1.0' encoding='{encoding}'?><r>\u{e9}</r>");
    for (name, bytes, content_type, encoding) in [
        ("undeclared", "<r>\u{e9}</r>".into(), "text/xml", "UTF-8"),
        (
            "marked",
            "\u{feff}<r>\u{e9}</r>".into(),
            "text/xml",
            "UTF-8",
        ),
        (
            "declared",
            latin.to_vec(),
            "application/xhtml+xml",
            "windows-1252",
        ),
        (
            "header",
            text("iso-8859-1").into(),
            "text/xml;charset=utf-8",
            "UTF-8",
        ),
        ("wide label", text("utf-16").into(), "text/xml", "UTF-8"),
        (
            "unknown label",
            text("nonsense").into(),
            "text/xml",
            "UTF-8",
        ),
        (
            "little endian",
            utf16("<r>\u{e9}</r>", u16::to_le_bytes),
            "image/svg+xml",
            "UTF-16LE",
        ),
        (
            "big endian",
            utf16("<r>\u{e9}</r>", u16::to_be_bytes),
            "image/svg+xml",
            "UTF-16BE",
        ),
        (
            "marked little endian",
            utf16("\u{feff}<r>\u{e9}</r>", u16::to_le_bytes),
            "text/xml;charset=utf-8",
            "UTF-16LE",
        ),
    ] {
        let (source, used) = decode(&bytes, content_type);
        assert_eq!(used, encoding, "{name}");
        assert!(source.ends_with("<r>\u{e9}</r>"), "{name}: {source:?}");
        assert!(source.starts_with('<'), "{name}: {source:?}");
    }
}

#[test]
fn malformed_bytes_end_an_xml_document_but_not_an_html_one() {
    let bytes = b"<html xmlns='http://www.w3.org/1999/xhtml'>\n<p>a\xFFb</p></html>";
    assert!(decode(bytes, "text/html").0.contains("a\u{fffd}b"));

    let decoded = decode_html_document(bytes, Some("text/xml"), HtmlDecodeOptions::default());
    let dom = ScriptedDom::from_decoded_document(&decoded, HtmlDecodeOptions::default());
    let root = dom.dom_children(dom.document()).next().expect("a root");
    let report = dom.dom_children(root).next().expect("a report");
    let message = dom.child_text_content(report);
    assert!(
        message.contains("not valid in the document's encoding"),
        "{message}"
    );
    assert!(message.contains("line 2"), "{message}");
}
