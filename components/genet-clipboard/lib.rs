use std::collections::BTreeMap;
use std::fmt;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Mime {
    TextPlain,
    TextHtml,
    ImagePng,
    UriList,
    Custom(String),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct ClipboardItem {
    text: Option<String>,
    html: Option<String>,
    image: Option<Image>,
    uris: Option<Vec<String>>,
    custom: BTreeMap<String, Vec<u8>>,
}

impl ClipboardItem {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn with_html(mut self, html: impl Into<String>) -> Self {
        self.html = Some(html.into());
        self
    }

    pub fn with_image(mut self, image: Image) -> Self {
        self.image = Some(image);
        self
    }

    pub fn with_uris(mut self, uris: Vec<String>) -> Self {
        self.uris = Some(uris);
        self
    }

    pub fn with_custom(mut self, media_type: impl Into<String>, data: Vec<u8>) -> Self {
        self.custom.insert(media_type.into(), data);
        self
    }

    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    pub fn html(&self) -> Option<&str> {
        self.html.as_deref()
    }

    pub fn image(&self) -> Option<&Image> {
        self.image.as_ref()
    }

    pub fn uris(&self) -> Option<&[String]> {
        self.uris.as_deref()
    }

    pub fn custom(&self, media_type: &str) -> Option<&[u8]> {
        self.custom.get(media_type).map(Vec::as_slice)
    }

    pub fn customs(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.custom
            .iter()
            .map(|(mime, data)| (mime.as_str(), data.as_slice()))
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_none()
            && self.html.is_none()
            && self.image.is_none()
            && self.uris.is_none()
            && self.custom.is_empty()
    }

    pub fn formats(&self) -> Vec<Mime> {
        let mut formats = Vec::new();
        if self.html.is_some() {
            formats.push(Mime::TextHtml);
        }
        if self.image.is_some() {
            formats.push(Mime::ImagePng);
        }
        if self.uris.is_some() {
            formats.push(Mime::UriList);
        }
        if self.text.is_some() {
            formats.push(Mime::TextPlain);
        }
        for mime in self.custom.keys() {
            formats.push(Mime::Custom(mime.clone()));
        }
        formats
    }
}

pub trait Clipboard {
    fn read(&mut self) -> Result<ClipboardItem, ClipboardError>;

    fn write(&mut self, item: &ClipboardItem) -> Result<(), ClipboardError>;

    fn read_format(&mut self, media_type: &str) -> Result<Vec<u8>, ClipboardError>;

    fn clear(&mut self) -> Result<(), ClipboardError>;

    /// Only the text. `read` fetches everything there is, images and files included.
    fn read_text(&mut self) -> Result<String, ClipboardError> {
        self.read()?
            .text()
            .map(str::to_owned)
            .ok_or(ClipboardError::Empty)
    }
}

pub trait TextClipboard {
    fn get_text(&mut self) -> Result<String, ClipboardError>;

    fn set_text(&mut self, text: &str) -> Result<(), ClipboardError>;
}

impl<C: Clipboard> TextClipboard for C {
    fn get_text(&mut self) -> Result<String, ClipboardError> {
        self.read_text()
    }

    fn set_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.write(&ClipboardItem::new().with_text(text))
    }
}

#[derive(Debug)]
pub enum ClipboardError {
    Unavailable(String),
    Empty,
    Backend(String),
    Unsupported(String),
}

impl fmt::Display for ClipboardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(why) => write!(f, "clipboard unavailable: {why}"),
            Self::Empty => f.write_str("clipboard holds nothing to read"),
            Self::Backend(why) => write!(f, "clipboard error: {why}"),
            Self::Unsupported(what) => write!(f, "clipboard cannot carry {what}"),
        }
    }
}

impl std::error::Error for ClipboardError {}

#[derive(Debug, Default)]
pub struct MemoryClipboard {
    item: ClipboardItem,
}

impl MemoryClipboard {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Clipboard for MemoryClipboard {
    fn read(&mut self) -> Result<ClipboardItem, ClipboardError> {
        if self.item.is_empty() {
            Err(ClipboardError::Empty)
        } else {
            Ok(self.item.clone())
        }
    }

    fn write(&mut self, item: &ClipboardItem) -> Result<(), ClipboardError> {
        self.item = item.clone();
        Ok(())
    }

    fn read_format(&mut self, media_type: &str) -> Result<Vec<u8>, ClipboardError> {
        self.item
            .custom(media_type)
            .map(<[u8]>::to_vec)
            .ok_or(ClipboardError::Empty)
    }

    fn clear(&mut self) -> Result<(), ClipboardError> {
        self.item = ClipboardItem::default();
        Ok(())
    }
}

#[cfg(feature = "system")]
mod system;
#[cfg(feature = "system")]
pub use system::SystemClipboard;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_clipboard_round_trips_a_multi_format_item() {
        let mut clipboard = MemoryClipboard::new();
        assert!(matches!(clipboard.read(), Err(ClipboardError::Empty)));

        let item = ClipboardItem::new()
            .with_text("a loop")
            .with_html("<b>a loop</b>")
            .with_image(Image {
                width: 1,
                height: 1,
                rgba: vec![10, 20, 30, 255],
            })
            .with_uris(vec!["file:///song.wav".to_string()])
            .with_custom("audio/wav", vec![1, 2, 3]);
        clipboard.write(&item).unwrap();

        let read = clipboard.read().unwrap();
        assert_eq!(read, item);
        assert_eq!(read.text(), Some("a loop"));
        assert_eq!(read.html(), Some("<b>a loop</b>"));
        assert_eq!(read.image().unwrap().rgba, vec![10, 20, 30, 255]);
        assert_eq!(
            read.uris(),
            Some(["file:///song.wav".to_string()].as_slice())
        );
        assert_eq!(read.custom("audio/wav"), Some([1, 2, 3].as_slice()));
        assert_eq!(clipboard.read_format("audio/wav").unwrap(), vec![1, 2, 3]);

        clipboard.clear().unwrap();
        assert!(matches!(clipboard.read(), Err(ClipboardError::Empty)));
    }

    #[test]
    fn formats_are_listed_richest_first() {
        let item = ClipboardItem::new()
            .with_text("t")
            .with_html("<i>t</i>")
            .with_image(Image {
                width: 1,
                height: 1,
                rgba: vec![0, 0, 0, 0],
            })
            .with_uris(vec!["u".to_string()]);
        assert_eq!(
            item.formats(),
            vec![
                Mime::TextHtml,
                Mime::ImagePng,
                Mime::UriList,
                Mime::TextPlain
            ]
        );
    }

    #[test]
    fn text_convenience_reads_and_writes_over_the_typed_api() {
        let mut clipboard = MemoryClipboard::new();
        assert!(matches!(clipboard.get_text(), Err(ClipboardError::Empty)));
        clipboard.set_text("ab12cd").unwrap();
        assert_eq!(clipboard.get_text().unwrap(), "ab12cd");
        clipboard
            .write(&ClipboardItem::new().with_image(Image {
                width: 1,
                height: 1,
                rgba: vec![1, 2, 3, 4],
            }))
            .unwrap();
        assert!(matches!(clipboard.get_text(), Err(ClipboardError::Empty)));
    }

    #[test]
    fn empty_and_unavailable_render_differently() {
        assert_ne!(
            ClipboardError::Empty.to_string(),
            ClipboardError::Unavailable("no display".to_string()).to_string()
        );
    }
}
