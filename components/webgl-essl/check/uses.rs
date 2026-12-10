/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::collections::{HashMap, HashSet};

use crate::ast::FunctionDef;
use crate::span::Span;

#[derive(Default)]
pub(super) struct ShaderUses {
    current: Option<Span>,
    main: Option<Span>,
    functions: HashMap<Span, FunctionUses>,
}

#[derive(Default)]
struct FunctionUses {
    globals: HashSet<Span>,
    arrays: HashMap<Span, (Span, u32)>,
    calls: HashSet<Span>,
}

impl ShaderUses {
    pub(super) fn enter(&mut self, function: &FunctionDef) {
        self.current = Some(function.name_span);
        self.functions.entry(function.name_span).or_default();
        if function.name == "main" {
            self.main = self.current;
        }
    }

    pub(super) fn leave(&mut self) {
        self.current = None;
    }

    pub(super) fn reference(
        &mut self,
        declaration: Span,
        reference: Span,
        array_length: Option<u32>,
    ) {
        if let Some(uses) = self
            .current
            .and_then(|function| self.functions.get_mut(&function))
        {
            uses.globals.insert(declaration);
            if let Some(size) = array_length {
                uses.arrays.insert(reference, (declaration, size));
            }
        }
    }

    pub(super) fn limit_array_reference(&mut self, reference: Span, size: u32) {
        if let Some(uses) = self
            .current
            .and_then(|function| self.functions.get_mut(&function))
            && let Some((_, extent)) = uses.arrays.get_mut(&reference)
        {
            *extent = size;
        }
    }

    pub(super) fn call(&mut self, declaration: Span) {
        if let Some(uses) = self
            .current
            .and_then(|function| self.functions.get_mut(&function))
        {
            uses.calls.insert(declaration);
        }
    }

    /// GLSL static use follows the overload that was actually resolved,
    /// excluding a declaration mentioned only in an unreachable function.
    pub(super) fn reachable_globals(self) -> (HashSet<Span>, HashMap<Span, u32>) {
        let mut stack: Vec<_> = self.main.into_iter().collect();
        let mut reached = HashSet::new();
        let mut globals = HashSet::new();
        let mut array_sizes = HashMap::<Span, u32>::new();
        while let Some(function) = stack.pop() {
            if reached.insert(function)
                && let Some(uses) = self.functions.get(&function)
            {
                globals.extend(uses.globals.iter().copied());
                for &(declaration, size) in uses.arrays.values() {
                    let result = array_sizes.entry(declaration).or_default();
                    *result = (*result).max(size);
                }
                stack.extend(uses.calls.iter().copied());
            }
        }
        (globals, array_sizes)
    }
}
