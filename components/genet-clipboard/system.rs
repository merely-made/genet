use std::borrow::Cow;
use std::path::PathBuf;

use arboard::{Clipboard as Arboard, ImageData};

use crate::{Clipboard, ClipboardError, ClipboardItem, Image};

pub struct SystemClipboard {
    inner: Arboard,
}

impl SystemClipboard {
    pub fn new() -> Result<Self, ClipboardError> {
        Arboard::new()
            .map(|inner| Self { inner })
            .map_err(|error| ClipboardError::Unavailable(error.to_string()))
    }
}

impl Clipboard for SystemClipboard {
    fn read(&mut self) -> Result<ClipboardItem, ClipboardError> {
        let mut item = ClipboardItem::new();
        if let Ok(text) = self.inner.get_text() {
            item = item.with_text(text);
        }
        if let Ok(html) = self.inner.get().html() {
            item = item.with_html(html);
        }
        if let Ok(image) = self.inner.get_image() {
            item = item.with_image(Image {
                width: image.width,
                height: image.height,
                rgba: image.bytes.into_owned(),
            });
        }
        if let Ok(paths) = self.inner.get().file_list() {
            let uris: Vec<String> = paths
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            if !uris.is_empty() {
                item = item.with_uris(uris);
            }
        }
        if item.is_empty() {
            Err(ClipboardError::Empty)
        } else {
            Ok(item)
        }
    }

    fn write(&mut self, item: &ClipboardItem) -> Result<(), ClipboardError> {
        if let Some(image) = item.image() {
            self.inner
                .set_image(ImageData {
                    width: image.width,
                    height: image.height,
                    bytes: Cow::Borrowed(&image.rgba),
                })
                .map_err(map_error)
        } else if let Some(uris) = item.uris() {
            let paths: Vec<PathBuf> = uris.iter().map(PathBuf::from).collect();
            self.inner.set().file_list(&paths).map_err(map_error)
        } else if let Some(html) = item.html() {
            self.inner
                .set_html(html.to_owned(), item.text().map(str::to_owned))
                .map_err(map_error)
        } else if let Some(text) = item.text() {
            self.inner.set_text(text.to_owned()).map_err(map_error)
        } else if let Some((media_type, _)) = item.customs().next() {
            Err(ClipboardError::Unsupported(media_type.to_owned()))
        } else {
            self.inner.clear().map_err(map_error)
        }
    }

    fn read_format(&mut self, media_type: &str) -> Result<Vec<u8>, ClipboardError> {
        Err(ClipboardError::Unsupported(media_type.to_owned()))
    }

    fn clear(&mut self) -> Result<(), ClipboardError> {
        self.inner.clear().map_err(map_error)
    }

    fn read_text(&mut self) -> Result<String, ClipboardError> {
        self.inner.get_text().map_err(map_error)
    }
}

fn map_error(error: arboard::Error) -> ClipboardError {
    match error {
        arboard::Error::ContentNotAvailable => ClipboardError::Empty,
        arboard::Error::ClipboardNotSupported => ClipboardError::Unavailable(error.to_string()),
        other => ClipboardError::Backend(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextClipboard;

    #[test]
    #[ignore = "touches the real OS clipboard; run locally with --ignored"]
    fn system_clipboard_round_trips_its_primary_representation() {
        let mut clipboard = SystemClipboard::new().expect("a clipboard on this host");
        let restore = clipboard.get_text().ok();

        clipboard
            .write(
                &ClipboardItem::new()
                    .with_text("a loop")
                    .with_html("<b>a loop</b>")
                    .with_custom("application/x-genet-test", vec![1, 2, 3, 4]),
            )
            .unwrap();
        let read = clipboard.read().unwrap();
        assert_eq!(read.text(), Some("a loop"));
        assert_eq!(clipboard.read_text().unwrap(), "a loop");
        assert_eq!(read.html(), Some("<b>a loop</b>"));
        assert!(matches!(
            clipboard.read_format("application/x-genet-test"),
            Err(ClipboardError::Unsupported(_))
        ));

        clipboard
            .write(&ClipboardItem::new().with_image(Image {
                width: 2,
                height: 1,
                rgba: vec![255, 0, 0, 255, 0, 255, 0, 255],
            }))
            .unwrap();
        assert_eq!(clipboard.read().unwrap().image().expect("an image round-trips").width, 2);

        match restore {
            Some(text) => clipboard.set_text(&text).unwrap(),
            None => clipboard.clear().unwrap(),
        }
    }
}
