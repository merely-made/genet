use crate::LayoutDom;

/// The parent of `node` in the flat tree.
pub fn flat_parent<D: LayoutDom + ?Sized>(dom: &D, node: D::NodeId) -> Option<D::NodeId> {
    if !dom.has_shadow_trees() {
        return dom.parent(node);
    }
    dom.assigned_slot(node)
        .or_else(|| dom.parent(node))
        .or_else(|| dom.shadow_host(node))
}

/// What has the focus in a page, as far as a selector can ask.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PageFocus<Id> {
    /// The focused element and what holds it in the flat tree, from the inside out, each with
    /// whether it has the focus itself: the hosts of the shadow trees around the element do too.
    around: Vec<(Id, bool)>,
    shows: bool,
}

impl<Id> Default for PageFocus<Id> {
    fn default() -> Self {
        Self {
            around: Vec::new(),
            shows: false,
        }
    }
}

impl<Id: Copy + Eq> PageFocus<Id> {
    /// The focus is on `focused`, and `shows` says whether a person should see that.
    pub fn on<D: LayoutDom<NodeId = Id> + ?Sized>(dom: &D, focused: Id, shows: bool) -> Self {
        let mut around = Vec::new();
        let mut having = Some(focused);
        let mut at = Some(focused);
        while let Some(id) = at {
            if dom.element_name(id).is_some() {
                let has = having == Some(id);
                around.push((id, has));
                if has {
                    having = dom
                        .containing_shadow_root(id)
                        .and_then(|root| dom.shadow_host(root));
                }
            }
            at = flat_parent(dom, id);
        }
        Self { around, shows }
    }

    /// Whether `id` matches `:focus`.
    pub fn has(&self, id: Id) -> bool {
        self.around.iter().any(|&(at, has)| has && at == id)
    }

    /// Whether `id` matches `:focus-visible`.
    pub fn shows(&self, id: Id) -> bool {
        self.shows && self.around.first().is_some_and(|&(at, _)| at == id)
    }

    /// Whether `id` matches `:focus-within`.
    pub fn is_within(&self, id: Id) -> bool {
        self.around.iter().any(|&(at, _)| at == id)
    }

    pub fn around(&self) -> impl Iterator<Item = Id> + '_ {
        self.around.iter().map(|&(id, _)| id)
    }
}
