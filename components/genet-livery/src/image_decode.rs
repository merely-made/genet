#[cfg(feature = "image-decode")]
pub(crate) struct DecodedImage(image::DynamicImage);

#[cfg(not(feature = "image-decode"))]
pub(crate) enum DecodedImage {}

pub(crate) fn decode(bytes: &[u8]) -> Option<DecodedImage> {
    #[cfg(feature = "image-decode")]
    {
        image::load_from_memory(bytes).ok().map(DecodedImage)
    }
    #[cfg(not(feature = "image-decode"))]
    {
        let _ = bytes;
        None
    }
}

#[cfg(feature = "image-decode")]
impl DecodedImage {
    pub(crate) fn into_rgba8(self) -> (u32, u32, Vec<u8>) {
        let rgba = self.0.to_rgba8();
        let (width, height) = rgba.dimensions();
        (width, height, rgba.into_raw())
    }
}

#[cfg(not(feature = "image-decode"))]
impl DecodedImage {
    pub(crate) fn into_rgba8(self) -> (u32, u32, Vec<u8>) {
        match self {}
    }
}

#[cfg(test)]
mod tests {
    use super::decode;

    const BLUE_2X3_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x08, 0x06, 0x00, 0x00, 0x00, 0xB9,
        0xEA, 0xDE, 0x81, 0x00, 0x00, 0x00, 0x10, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x60,
        0x60, 0xF8, 0xFF, 0x1F, 0x82, 0xD1, 0x19, 0x00, 0x95, 0x85, 0x0B, 0xF5, 0x0D, 0x46, 0x61,
        0x32, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    #[cfg(feature = "image-decode")]
    #[test]
    fn decodes_size_and_pixels_with_the_feature() {
        let image = decode(BLUE_2X3_PNG).expect("feature build decodes PNG");
        let (width, height, rgba) = image.into_rgba8();
        assert_eq!((width, height), (2, 3));
        assert_eq!(rgba.len(), 2 * 3 * 4);
        assert!(rgba.chunks(4).all(|pixel| pixel == [0, 0, 255, 255]));
    }

    #[cfg(not(feature = "image-decode"))]
    #[test]
    fn decodes_nothing_without_the_feature() {
        assert!(decode(BLUE_2X3_PNG).is_none());
    }
}
