#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MarkupSyntax {
    #[default]
    Html,
    Xml,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DocumentFormat {
    pub syntax: MarkupSyntax,
    pub content_type: String,
}

impl Default for DocumentFormat {
    fn default() -> Self {
        Self {
            syntax: MarkupSyntax::Html,
            content_type: "text/html".into(),
        }
    }
}

impl DocumentFormat {
    pub fn from_content_type(header: Option<&str>) -> Self {
        let essence = header
            .and_then(|header| header.split(';').next())
            .map(|essence| essence.trim().to_ascii_lowercase())
            .filter(|essence| essence.contains('/'));
        let Some(content_type) = essence else {
            return Self::default();
        };
        let is_xml = content_type.ends_with("+xml")
            || matches!(content_type.as_str(), "text/xml" | "application/xml");
        Self {
            syntax: if is_xml {
                MarkupSyntax::Xml
            } else {
                MarkupSyntax::Html
            },
            content_type,
        }
    }

    pub fn is_html(&self) -> bool {
        self.syntax == MarkupSyntax::Html
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_content_type_chooses_the_syntax() {
        for (header, syntax, content_type) in [
            (None, MarkupSyntax::Html, "text/html"),
            (Some(""), MarkupSyntax::Html, "text/html"),
            (Some("nonsense"), MarkupSyntax::Html, "text/html"),
            (
                Some("text/html; charset=utf-8"),
                MarkupSyntax::Html,
                "text/html",
            ),
            (Some(" Text/XML ;charset=x"), MarkupSyntax::Xml, "text/xml"),
            (
                Some("application/xml"),
                MarkupSyntax::Xml,
                "application/xml",
            ),
            (
                Some("application/xhtml+xml"),
                MarkupSyntax::Xml,
                "application/xhtml+xml",
            ),
            (Some("image/svg+xml"), MarkupSyntax::Xml, "image/svg+xml"),
            (
                Some("application/rss+xml"),
                MarkupSyntax::Xml,
                "application/rss+xml",
            ),
            (Some("text/xml-ish"), MarkupSyntax::Html, "text/xml-ish"),
        ] {
            let format = DocumentFormat::from_content_type(header);
            assert_eq!(format.syntax, syntax, "{header:?}");
            assert_eq!(format.content_type, content_type, "{header:?}");
        }
    }
}
