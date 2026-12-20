use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct PendingWork {
    pub loads: usize,
    pub microtasks: bool,
    pub layout_dirty: bool,
    pub next_timer_ms: Option<f64>,
    pub animation_frames: bool,
    pub animations: bool,
}

impl PendingWork {
    pub fn settled(&self) -> bool {
        self.loads == 0 && !self.microtasks && !self.layout_dirty
    }

    pub fn fully_idle(&self) -> bool {
        self.settled() && self.next_timer_ms.is_none() && !self.animation_frames && !self.animations
    }
}

pub trait QuiescenceQuery {
    fn pending_work(&mut self) -> PendingWork;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settled_ignores_the_perpetual_sources() {
        let breathing = PendingWork {
            next_timer_ms: Some(400.0),
            animation_frames: true,
            animations: true,
            ..PendingWork::default()
        };
        assert!(
            breathing.settled(),
            "a surface that is only animating is settled, or every game loop hangs the harness"
        );
        assert!(!breathing.fully_idle());
    }

    #[test]
    fn settled_blocks_on_work_that_finishes() {
        for pending in [
            PendingWork {
                loads: 1,
                ..PendingWork::default()
            },
            PendingWork {
                microtasks: true,
                ..PendingWork::default()
            },
            PendingWork {
                layout_dirty: true,
                ..PendingWork::default()
            },
        ] {
            assert!(!pending.settled(), "{pending:?} must block settle");
        }
        assert!(PendingWork::default().settled());
        assert!(PendingWork::default().fully_idle());
    }
}
