// SPDX-License-Identifier: MIT OR Apache-2.0

use std::ops::Deref;
use std::vec::Drain;

pub(super) struct OpenElements<Handle> {
    elements: Vec<Handle>,
    p_in_button_scope: Vec<bool>,
}

impl<Handle> Default for OpenElements<Handle> {
    fn default() -> Self {
        Self {
            elements: Vec::new(),
            p_in_button_scope: Vec::new(),
        }
    }
}

impl<Handle> Deref for OpenElements<Handle> {
    type Target = [Handle];

    fn deref(&self) -> &[Handle] {
        &self.elements
    }
}

impl<Handle> OpenElements<Handle> {
    pub(super) fn push(&mut self, element: Handle) {
        self.elements.push(element);
    }

    pub(super) fn pop(&mut self) -> Option<Handle> {
        let popped = self.elements.pop();
        self.p_in_button_scope.truncate(self.elements.len());
        popped
    }

    pub(super) fn truncate(&mut self, len: usize) {
        self.p_in_button_scope.truncate(len);
        self.elements.truncate(len);
    }

    pub(super) fn insert(&mut self, index: usize, element: Handle) {
        self.p_in_button_scope.truncate(index);
        self.elements.insert(index, element);
    }

    pub(super) fn remove(&mut self, index: usize) -> Handle {
        self.p_in_button_scope.truncate(index);
        self.elements.remove(index)
    }

    pub(super) fn replace(&mut self, index: usize, element: Handle) {
        self.p_in_button_scope.truncate(index);
        self.elements[index] = element;
    }

    pub(super) fn drain(&mut self) -> Drain<'_, Handle> {
        self.p_in_button_scope.clear();
        self.elements.drain(..)
    }

    pub(super) fn p_in_button_scope(
        &mut self,
        decide: impl Fn(&Handle) -> Option<bool>,
    ) -> bool {
        for element in &self.elements[self.p_in_button_scope.len()..] {
            let below = self.p_in_button_scope.last().copied().unwrap_or(false);
            self.p_in_button_scope.push(decide(element).unwrap_or(below));
        }
        self.p_in_button_scope.last().copied().unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::OpenElements;

    fn fresh(names: &[char]) -> bool {
        names
            .iter()
            .rev()
            .find_map(|name| decide(name))
            .unwrap_or(false)
    }

    fn decide(name: &char) -> Option<bool> {
        match name {
            'p' => Some(true),
            'b' => Some(false),
            _ => None,
        }
    }

    #[test]
    fn a_remembered_answer_matches_a_fresh_walk_after_every_change() {
        let mut open = OpenElements::default();
        let mut state = 0x2545_f491_4f6c_dd1du64;
        for _ in 0..20_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let name = ['d', 'd', 'd', 'd', 'p', 'b'][(state >> 8) as usize % 6];
            let at = (state >> 16) as usize % (open.len() + 1);
            match state % 9 {
                0..=3 => open.push(name),
                4 => drop(open.pop()),
                5 => open.insert(at, name),
                6 if at < open.len() => drop(open.remove(at)),
                7 if at < open.len() => open.replace(at, name),
                8 if open.len() > 40 => open.truncate(at),
                _ => {},
            }
            if state >> 60 < 12 {
                assert_eq!(open.p_in_button_scope(decide), fresh(&open));
            }
        }
        open.drain();
        assert!(!open.p_in_button_scope(decide));
    }
}
