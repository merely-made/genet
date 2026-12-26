use std::collections::HashMap;

use livery::{
    cascade::CascadeLayer,
    media::Device,
    stylesheet::{LayerTree, StyleRule},
};

use super::StyleSet;

/// The cascade layers that the rules of one author sheet stand in.
#[derive(Clone, Debug)]
pub(super) struct SheetLayers {
    /// The layers that the sheet opens or names itself, in the order of its own list.
    own: Vec<CascadeLayer>,
}

impl SheetLayers {
    pub(super) fn of(&self, rule: &StyleRule) -> CascadeLayer {
        self.at(rule.declared_layer())
    }

    pub(super) fn at(&self, declared: Option<usize>) -> CascadeLayer {
        declared
            .and_then(|layer| self.own.get(layer).copied())
            .unwrap_or(CascadeLayer::Unlayered)
    }
}

impl StyleSet {
    pub(super) fn has_layers(&self) -> bool {
        self.authors.iter().any(|sheet| !sheet.layers().is_empty())
    }

    /// Puts the layers of the author sheets in order, for each tree by itself. `tree_of` tells the
    /// tree of a sheet. A layer that a media query leaves out doesn't count.
    pub(super) fn sheet_layers(
        &self,
        device: &Device,
        tree_of: impl Fn(usize) -> Option<u64>,
    ) -> Vec<SheetLayers> {
        let mut trees: HashMap<Option<u64>, LayerTree> = HashMap::new();
        let mut places = Vec::with_capacity(self.authors.len());
        for (sheet, author) in self.authors.iter().enumerate() {
            let tree = trees.entry(tree_of(sheet)).or_default();
            let mut own: Vec<usize> = Vec::with_capacity(author.layers().len());
            for layer in author.layers() {
                let outer = layer.outer().map_or(LayerTree::OUTSIDE, |outer| own[outer]);
                own.push(if layer.conditions().hold_for_names(device) {
                    tree.declare(outer, layer.name())
                } else {
                    LayerTree::OUTSIDE
                });
            }
            places.push(own);
        }
        let orders: HashMap<_, _> = trees
            .into_iter()
            .map(|(tree, layers)| (tree, layers.order()))
            .collect();
        places
            .into_iter()
            .enumerate()
            .map(|(sheet, own)| {
                let order = &orders[&tree_of(sheet)];
                let own = own.into_iter().map(|place| order[place]).collect();
                SheetLayers { own }
            })
            .collect()
    }
}
