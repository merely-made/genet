use livery::selector::{PseudoClass, StatePseudoClass, StateReach};

use super::*;

impl StyleSet {
    pub(super) fn index_states(&mut self) {
        let asked = self.rules.iter().flat_map(StyleRule::state_dependencies);
        self.states = asked.collect();
    }

    /// Whose match a change of `state` on `id` can decide, if any rule asks about it.
    pub(crate) fn state_reach<D: LayoutDom>(
        &self,
        tree: &SelectorTree<'_, D>,
        id: D::NodeId,
        state: StatePseudoClass,
    ) -> Option<StateReach>
    where
        D::NodeId: Copy + Eq + Hash,
    {
        let element = tree.element(id)?;
        let state = PseudoClass::State(state);
        self.states
            .iter()
            .filter(|asked| *asked.state() == state && asked.may_ask(&element))
            .map(StateDependency::reach)
            .max()
    }

    /// Whether a rule asks about any of the states that changed after `generation`.
    pub(crate) fn asks_about_states<D: LayoutDom>(
        &self,
        dom: &D,
        states: &InteractionStates<D::NodeId>,
        generation: u64,
    ) -> bool
    where
        D::NodeId: Copy + Eq + Hash,
    {
        let Some(changed) = states.changed_since(generation) else {
            return true;
        };
        let tree = SelectorTree::new(dom, states);
        let relational = || {
            self.relational
                .iter()
                .any(RelationalDependency::reads_state)
        };
        !changed.is_empty()
            && (relational()
                || changed
                    .iter()
                    .filter(|(id, _)| dom.is_live(*id))
                    .any(|(id, state)| self.state_reach(&tree, *id, *state).is_some()))
    }
}
