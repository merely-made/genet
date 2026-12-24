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
    Script,
    Style,
    Text,
    Video,
    Worker,
}
