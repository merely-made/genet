use buckram::{ContainingBlock, CssBox, PositioningScheme};

use super::*;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Standing {
    scroll: (f32, f32),
    in_window: bool,
}

impl Standing {
    pub(super) fn scrolled(self, offset: Option<&(f32, f32)>) -> Self {
        let (x, y) = offset.copied().unwrap_or_default();
        Self {
            scroll: (self.scroll.0 + x, self.scroll.1 + y),
            ..self
        }
    }

    fn page_scope(self) -> Option<StackingScope> {
        scroll_spec((-self.scroll.0, -self.scroll.1)).map(StackingScope::Scroll)
    }

    fn window_scope(self) -> Option<StackingScope> {
        if self.in_window {
            return self.page_scope();
        }
        Some(StackingScope::Window(TransformSpec {
            origin: LayoutPoint::new(0.0, 0.0),
            transform: LayoutTransform::translation(self.scroll.0, self.scroll.1, 0.0),
            kind: TransformKind::Standard,
        }))
    }
}

#[derive(Clone, Default)]
pub(super) struct Scopes {
    around: Vec<StackingScope>,
    absolute: usize,
    fixed: usize,
    standing: Standing,
}

impl Scopes {
    pub(super) fn new(standing: Standing) -> Self {
        Self {
            standing,
            ..Self::default()
        }
    }

    pub(super) fn around(&self) -> Vec<StackingScope> {
        self.around.clone()
    }

    pub(super) fn narrowed<Id>(&self, css_box: &CssBox<Id>) -> Option<Self> {
        let is_initial = css_box.containing_block == ContainingBlock::Initial;
        let kept = match css_box.positioning {
            PositioningScheme::Absolute if is_initial => {
                return self.starting_over(self.standing.page_scope());
            },
            PositioningScheme::Fixed if is_initial => {
                return self.starting_over(self.standing.window_scope());
            },
            PositioningScheme::Absolute => self.absolute,
            PositioningScheme::Fixed => self.fixed,
            _ => return None,
        };
        (kept < self.around.len()).then(|| Self {
            around: self.around[..kept].to_vec(),
            absolute: self.absolute.min(kept),
            fixed: self.fixed.min(kept),
            standing: self.standing,
        })
    }

    fn starting_over(&self, scope: Option<StackingScope>) -> Option<Self> {
        (scope.is_some() || !self.around.is_empty()).then(|| Self {
            around: scope.into_iter().collect(),
            ..Self::new(self.standing)
        })
    }

    pub(super) fn enter<Id>(
        &mut self,
        css_box: Option<&CssBox<Id>>,
        added: impl IntoIterator<Item = StackingScope>,
    ) -> [usize; 3] {
        let before = [self.around.len(), self.absolute, self.fixed];
        self.around.extend(added);
        if let Some(css_box) = css_box {
            let holds = css_box.containing_block_establishment;
            if holds.absolute {
                self.absolute = self.around.len();
            }
            if holds.fixed {
                self.fixed = self.around.len();
            }
        }
        before
    }

    pub(super) fn leave(&mut self, [around, absolute, fixed]: [usize; 3]) {
        self.around.truncate(around);
        (self.absolute, self.fixed) = (absolute, fixed);
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct WindowSlot {
    pub(super) command_index: usize,
    pub(super) order: u64,
}

impl PaintBuilder<'_> {
    pub(super) fn open_scopes(&mut self, scopes: &[StackingScope]) -> Standing {
        let before = self.standing;
        for scope in scopes {
            match scope {
                StackingScope::Clip(_) => {},
                StackingScope::Scroll(spec) => {
                    let moved = (-spec.transform.m41, -spec.transform.m42);
                    self.standing = self.standing.scrolled(Some(&moved));
                },
                StackingScope::Window(_) => {
                    self.standing = Standing {
                        in_window: true,
                        ..Standing::default()
                    };
                    let slot = WindowSlot {
                        command_index: self.commands.len(),
                        order: self.next_slot_order,
                    };
                    self.window_slots.push(slot);
                    self.next_slot_order += 1;
                },
            }
            self.commands.edit().push(scope.push());
        }
        before
    }

    pub(super) fn close_scopes(&mut self, scopes: &[StackingScope], before: Standing) {
        for scope in scopes.iter().rev() {
            self.commands.edit().push(scope.pop());
        }
        self.standing = before;
    }
}

impl LiveryPaintList {
    pub fn has_window_boxes(&self) -> bool {
        !self.window_slots.is_empty()
    }

    pub(super) fn keep_window_boxes(&mut self, x: f32, y: f32) {
        for index in 0..self.window_slots.len() {
            let command = self.window_slots[index].command_index;
            if let Some(PaintCmd::PushTransform(spec)) = self.commands.edit().get_mut(command) {
                spec.transform.m41 -= x;
                spec.transform.m42 -= y;
            }
        }
    }
}
