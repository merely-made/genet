use super::*;

/// A character and its box. Characters that share a glyph, such as the letters of
/// a ligature, share its width.
#[derive(Clone, Debug, PartialEq)]
pub struct TextCluster<Id> {
    pub node: Id,
    /// Bytes of the text that `node` shows.
    pub range: Range<usize>,
    pub rect: TextRect,
    pub rtl: bool,
}

impl<Id: Copy + Eq + Hash> crate::LiveryLayout<Id> {
    /// The font area of every cluster in document coordinates, as in `text_rects`.
    pub fn text_clusters(&self) -> impl Iterator<Item = TextCluster<Id>> + '_ {
        self.clusters(|cluster| cluster.area)
    }

    /// The line box of each cluster in document coordinates, as used for
    /// selection and caret placement. A font can extend beyond its line.
    pub fn selection_clusters(&self) -> impl Iterator<Item = TextCluster<Id>> + '_ {
        self.clusters(|cluster| cluster.fragment)
    }

    fn clusters(
        &self,
        rect: fn(&RetainedTextCluster<Id>) -> Fragment,
    ) -> impl Iterator<Item = TextCluster<Id>> + '_ {
        self.text_frame()
            .into_iter()
            .flat_map(|frame| &frame.text_clusters)
            .map(move |cluster| TextCluster {
                node: cluster.source,
                range: cluster.range.clone(),
                rect: rect(cluster).into(),
                rtl: cluster.rtl,
            })
    }
}

impl<Id: Copy + Eq + Hash> TextFrame<Id> {
    pub(crate) fn shown_text(&self, node: Id) -> Option<&str> {
        self.text_values.get(&node).map(String::as_str)
    }
}
