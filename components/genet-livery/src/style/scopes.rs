use std::{collections::HashMap, hash::Hash};

use layout_dom_api::LayoutDom;
use livery::{
    cascade::{CascadeLayer, MatchedCustomDeclaration, MatchedDeclaration},
    media::Device,
};

use super::{StyleSet, layers::SheetLayers};

/// Where the rules of the author sheets stand: in which shadow tree and in which cascade layer.
pub(crate) struct TreeScopes<Id> {
    sheets: Vec<SheetScope<Id>>,
    depths: HashMap<u64, u32>,
}

struct SheetScope<Id> {
    shadow: Option<(u64, Id)>,
    layers: SheetLayers,
}

/// The place of a rule in the cascade of one element.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct RulePlace {
    tree: u32,
    layer: CascadeLayer,
}

impl RulePlace {
    pub(super) fn give(self, declarations: &mut [MatchedDeclaration]) {
        for matched in declarations {
            (matched.tree, matched.layer) = (self.tree, self.layer);
        }
    }

    pub(super) fn give_custom(self, declarations: &mut [MatchedCustomDeclaration]) {
        for matched in declarations {
            (matched.tree, matched.layer) = (self.tree, self.layer);
        }
    }
}

impl<Id: Copy + Eq> TreeScopes<Id> {
    fn empty() -> Self {
        Self {
            sheets: Vec::new(),
            depths: HashMap::new(),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.sheets.is_empty()
    }

    fn sheet_of(&self, style_set: &StyleSet, rule: usize) -> Option<&SheetScope<Id>> {
        self.sheets.get((*style_set.rule_sheets.get(rule)?)?)
    }

    pub(super) fn scope_of(&self, style_set: &StyleSet, rule: usize) -> Option<(u64, Id)> {
        self.sheet_of(style_set, rule)?.shadow
    }

    /// How many shadow trees are around the nodes of the tree with this root.
    pub(super) fn depth(&self, shadow_root: Option<u64>) -> u32 {
        shadow_root
            .and_then(|root| self.depths.get(&root).copied())
            .unwrap_or(0)
    }

    /// The place that a rule has for `element`. The rules that a shadow tree has for its own host
    /// count as the innermost.
    pub(super) fn place(&self, style_set: &StyleSet, rule: usize, element: Id) -> RulePlace {
        let held = &style_set.rules[rule];
        let Some(sheet) = self.sheet_of(style_set, rule) else {
            return RulePlace {
                tree: 0,
                layer: held.layer(),
            };
        };
        let tree = match sheet.shadow {
            Some((_, host)) if host == element => u32::MAX,
            shadow => self.depth(shadow.map(|(root, _)| root)),
        };
        let layer = sheet.layers.of(held);
        RulePlace { tree, layer }
    }
}

pub(crate) fn tree_scopes<D>(
    dom: &D,
    style_set: &StyleSet,
    device: &Device,
) -> TreeScopes<D::NodeId>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if !dom.has_shadow_trees() && !style_set.has_layers() {
        return TreeScopes::empty();
    }
    let mut owner_scope: HashMap<u64, (u64, D::NodeId)> = HashMap::new();
    let mut depths = HashMap::new();
    for root in dom.shadow_roots() {
        let Some(host) = dom.shadow_host(root) else {
            continue;
        };
        let key = (dom.opaque_id(root), host);
        depths.insert(key.0, depth_of(dom, root));
        let mut pending = vec![root];
        while let Some(id) = pending.pop() {
            owner_scope.insert(dom.opaque_id(id), key);
            pending.extend(dom.dom_children(id));
        }
    }
    let shadows: Vec<_> = style_set
        .author_sheets()
        .iter()
        .map(|sheet| owner_scope.get(&sheet.owner_node()?).copied())
        .collect();
    let layers = style_set.sheet_layers(device, |sheet| shadows[sheet].map(|(root, _)| root));
    let sheets = shadows
        .into_iter()
        .zip(layers)
        .map(|(shadow, layers)| SheetScope { shadow, layers })
        .collect();
    TreeScopes { sheets, depths }
}

fn depth_of<D: LayoutDom>(dom: &D, shadow_root: D::NodeId) -> u32
where
    D::NodeId: Copy,
{
    let around = |root| {
        dom.shadow_host(root)
            .and_then(|host| dom.containing_shadow_root(host))
    };
    std::iter::successors(Some(shadow_root), |root| around(*root)).count() as u32
}
