use std::{
    cell::Cell,
    sync::atomic::{AtomicU8, Ordering},
    time::Instant,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Parse,
    Style,
    Layout,
    Paint,
}

impl Phase {
    const COUNT: usize = 4;

    const fn slot(self) -> usize {
        match self {
            Self::Parse => 0,
            Self::Style => 1,
            Self::Layout => 2,
            Self::Paint => 3,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Parse => "parse",
            Self::Style => "style",
            Self::Layout => "layout",
            Self::Paint => "paint",
        }
    }

    pub const ALL: [Self; Self::COUNT] = [Self::Parse, Self::Style, Self::Layout, Self::Paint];
}

static STATE: AtomicU8 = AtomicU8::new(0);

pub const ENV_FLAG: &str = "GENET_PHASE_TIMING";

thread_local! {
    static TOTALS: [Cell<u64>; Phase::COUNT] = const {
        [Cell::new(0), Cell::new(0), Cell::new(0), Cell::new(0)]
    };
}

pub fn enable() {
    STATE.store(2, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    match STATE.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let on = std::env::var(ENV_FLAG)
                .map(|value| !value.is_empty() && value != "0")
                .unwrap_or(false);
            STATE.store(if on { 2 } else { 1 }, Ordering::Relaxed);
            on
        },
    }
}

pub fn span(phase: Phase) -> Option<Span> {
    enabled().then(|| Span {
        phase,
        start: Instant::now(),
    })
}

#[derive(Debug)]
pub struct Span {
    phase: Phase,
    start: Instant,
}

impl Drop for Span {
    fn drop(&mut self) {
        let micros = u64::try_from(self.start.elapsed().as_micros()).unwrap_or(u64::MAX);
        TOTALS.with(|totals| {
            let slot = &totals[self.phase.slot()];
            slot.set(slot.get().saturating_add(micros));
        });
    }
}

pub fn take() -> [u64; Phase::COUNT] {
    TOTALS.with(|totals| {
        let mut out = [0; Phase::COUNT];
        for (slot, total) in out.iter_mut().zip(totals) {
            *slot = total.replace(0);
        }
        out
    })
}

pub fn peek() -> [u64; Phase::COUNT] {
    TOTALS.with(|totals| {
        let mut out = [0; Phase::COUNT];
        for (slot, total) in out.iter_mut().zip(totals) {
            *slot = total.get();
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn a_disabled_recorder_records_nothing() {
        let _guard = SERIAL.lock().unwrap_or_else(|error| error.into_inner());
        STATE.store(1, Ordering::Relaxed);
        let _ = take();
        assert!(span(Phase::Layout).is_none());
        assert_eq!(take(), [0; Phase::COUNT]);
    }

    #[test]
    fn enabled_spans_accumulate_per_phase_and_drain() {
        let _guard = SERIAL.lock().unwrap_or_else(|error| error.into_inner());
        enable();
        let _ = take();
        {
            let _style = span(Phase::Style);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        {
            let _layout = span(Phase::Layout);
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        {
            let _layout = span(Phase::Layout);
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        let totals = peek();
        assert_eq!(totals[Phase::Parse.slot()], 0);
        assert!(totals[Phase::Style.slot()] >= 1_000, "{totals:?}");
        assert!(
            totals[Phase::Layout.slot()] > totals[Phase::Style.slot()],
            "two layout spans sum: {totals:?}"
        );
        assert_eq!(take(), totals);
        assert_eq!(take(), [0; Phase::COUNT]);
        STATE.store(1, Ordering::Relaxed);
    }

    #[test]
    fn phase_names_are_stable_receipt_keys() {
        assert_eq!(
            Phase::ALL.map(Phase::name),
            ["parse", "style", "layout", "paint"]
        );
    }
}
