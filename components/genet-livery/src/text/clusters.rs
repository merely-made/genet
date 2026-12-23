use super::*;

/// A character and the box it is painted in. Characters that share a glyph, such as the letters of
/// a ligature, share its width.
#[derive(Clone, Debug, PartialEq)]
pub struct TextCluster<Id> {
    pub node: Id,
    /// Bytes of the text that `node` shows.
    pub range: Range<usize>,
    pub rect: TextRect,
    pub rtl: bool,
}

impl<Id: Copy + Eq + Hash> TextFrame<Id> {
    pub(crate) fn clusters(&self) -> impl Iterator<Item = TextCluster<Id>> + '_ {
        self.text_clusters.iter().map(|cluster| TextCluster {
            node: cluster.source,
            range: cluster.range.clone(),
            rect: TextRect {
                x: cluster.fragment.x,
                y: cluster.fragment.y,
                width: cluster.fragment.width,
                height: cluster.fragment.height,
            },
            rtl: cluster.rtl,
        })
    }

    pub(crate) fn shown_text(&self, node: Id) -> Option<&str> {
        self.text_values.get(&node).map(String::as_str)
    }
}
