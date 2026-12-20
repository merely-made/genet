use source_splice::{Patch, Source, Splice};

use super::{HtmlElementOrigin, HtmlElementSource, MappedHtmlDocument};

impl HtmlElementSource {
    pub fn write_tag(
        &self,
        base: Source<'_>,
        decoded: &MappedHtmlDocument,
        tag: &str,
    ) -> Option<Patch> {
        let HtmlElementOrigin::Implied { at: Some(at), .. } = self.origin else {
            return None;
        };
        valid_name(tag).then_some(())?;
        let mut splices = vec![insertion(decoded, at, &format!("<{tag}>"))?];
        if self.end_tag.is_none() && !has_void_end(tag) {
            splices.push(insertion(decoded, self.implied_end?, &format!("</{tag}>"))?);
        }
        Some(Patch {
            file: base.file,
            base: base.revision,
            splices,
        })
    }

    pub fn insert_after(
        &self,
        base: Source<'_>,
        decoded: &MappedHtmlDocument,
        tag: &str,
        markup: &str,
    ) -> Option<Patch> {
        let HtmlElementOrigin::Token { start } = &self.origin else {
            return None;
        };
        valid_name(tag).then_some(())?;
        let (at, written) = if let Some(end) = &self.end_tag {
            (end.end, markup.to_owned())
        } else if has_void_end(tag) {
            (start.end, markup.to_owned())
        } else {
            (self.implied_end?, format!("</{tag}>{markup}"))
        };
        Some(Patch {
            file: base.file,
            base: base.revision,
            splices: vec![insertion(decoded, at, &written)?],
        })
    }
}

fn insertion(decoded: &MappedHtmlDocument, original: usize, text: &str) -> Option<Splice> {
    let at = decoded.decoded_offset(original)?;
    let (bytes, replacement) = decoded.encode_edit(at..at, text).ok()?;
    Some(Splice {
        bytes,
        expect: Box::default(),
        replace: replacement.into_boxed_slice(),
    })
}

fn valid_name(tag: &str) -> bool {
    tag.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && tag
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b':'))
}

fn has_void_end(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}
