use std::collections::HashMap;

use livery::{
    cascade::CascadeLayer,
    media::Device,
    stylesheet::{ImportRule, LayerTree, StyleRule},
};

use super::StyleSet;

/// The cascade layers that the rules of one author sheet stand in.
#[derive(Clone, Debug)]
pub(super) struct SheetLayers {
    /// The layers that the sheet opens or names itself, in the order of its own list.
    own: Vec<CascadeLayer>,
    /// The layer that takes the whole sheet, when an import names one.
    around: CascadeLayer,
}

/// The same places in the tree of layers.
#[derive(Clone, Debug, Default)]
struct SheetPlaces {
    own: Vec<usize>,
    around: usize,
}

/// The layers of one tree while they are put together.
struct Declared<'a> {
    device: &'a Device,
    layers: &'a mut LayerTree,
    places: &'a mut [SheetPlaces],
}

impl SheetLayers {
    pub(super) fn of(&self, rule: &StyleRule) -> CascadeLayer {
        self.at(rule.declared_layer())
    }

    pub(super) fn at(&self, declared: Option<usize>) -> CascadeLayer {
        match declared {
            Some(layer) => {
                let layer = self.own.get(layer).copied();
                layer.unwrap_or(CascadeLayer::Unlayered)
            },
            None => self.around,
        }
    }
}

impl StyleSet {
    pub(super) fn has_layers(&self) -> bool {
        let mut sheets = self.authors.iter();
        sheets.any(|sheet| sheet.in_use && !sheet.layers().is_empty())
    }

    /// Puts the layers of the author sheets in order, for each tree by itself. `tree_of` tells the
    /// tree of a sheet. A layer that a media query leaves out doesn't count.
    pub(super) fn sheet_layers(
        &self,
        device: &Device,
        tree_of: impl Fn(usize) -> Option<u64>,
    ) -> Vec<SheetLayers> {
        let mut trees: HashMap<Option<u64>, LayerTree> = HashMap::new();
        let mut places = vec![SheetPlaces::default(); self.authors.len()];
        for (sheet, author) in self.authors.iter().enumerate() {
            if author.in_use && self.importer(sheet).is_none() {
                let mut declared = Declared {
                    device,
                    layers: trees.entry(tree_of(sheet)).or_default(),
                    places: &mut places,
                };
                self.declare_layers(sheet, LayerTree::OUTSIDE, &mut declared);
            }
        }
        let orders: HashMap<_, _> = trees
            .into_iter()
            .map(|(tree, layers)| (tree, layers.order()))
            .collect();
        places
            .into_iter()
            .enumerate()
            .map(|(sheet, places)| {
                let order = orders.get(&tree_of(sheet));
                let layer_at =
                    |place: usize| order.map_or(CascadeLayer::Unlayered, |order| order[place]);
                SheetLayers {
                    own: places.own.into_iter().map(layer_at).collect(),
                    around: layer_at(places.around),
                }
            })
            .collect()
    }

    fn declare_layers(&self, sheet: usize, around: usize, declared: &mut Declared<'_>) {
        let author = &self.authors[sheet];
        let mut imports = author.imports().peekable();
        let mut own: Vec<usize> = Vec::with_capacity(author.layers().len());
        for layer in author.layers() {
            while let Some((_, import)) = imports.next_if(|(item, _)| *item < layer.item()) {
                self.declare_imported(sheet, import, around, declared);
            }
            let outer = layer.outer().map_or(around, |outer| own[outer]);
            let place = if layer.conditions().hold_for_names(declared.device) {
                declared.layers.declare(outer, layer.name())
            } else {
                LayerTree::OUTSIDE
            };
            own.push(place);
            if let Some((_, import)) = imports.next_if(|(item, _)| *item == layer.item()) {
                self.declare_imported(sheet, import, place, declared);
            }
        }
        for (_, import) in imports {
            self.declare_imported(sheet, import, around, declared);
        }
        declared.places[sheet] = SheetPlaces { own, around };
    }

    fn declare_imported(
        &self,
        importer: usize,
        import: &ImportRule,
        around: usize,
        declared: &mut Declared<'_>,
    ) {
        if let Some(sheet) = self.imported_sheet(importer, import) {
            self.declare_layers(sheet, around, declared);
        }
    }
}
