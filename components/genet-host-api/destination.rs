#[derive(
    Clone, Copy, Debug, Default, Eq, Hash, PartialEq, serde::Deserialize, serde::Serialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Destination {
    #[default]
    Empty,
    Audio,
    Document,
    Font,
    Iframe,
    Image,
    Json,
    Report,
    Script,
    Style,
    Text,
    Video,
    Worker,
}

impl Destination {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "",
            Self::Audio => "audio",
            Self::Document => "document",
            Self::Font => "font",
            Self::Iframe => "iframe",
            Self::Image => "image",
            Self::Json => "json",
            Self::Report => "report",
            Self::Script => "script",
            Self::Style => "style",
            Self::Text => "text",
            Self::Video => "video",
            Self::Worker => "worker",
        }
    }
}
