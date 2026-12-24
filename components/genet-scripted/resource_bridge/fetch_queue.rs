use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};

type Thread = Box<dyn FnOnce() + Send>;
type Work = Box<dyn FnOnce(FetchSlot) + Send>;

#[derive(Default)]
struct State {
    running: usize,
    waiting: VecDeque<(Option<u64>, Work)>,
}

pub(super) struct FetchQueue {
    limit: usize,
    spawn: fn(Thread) -> io::Result<()>,
    state: Mutex<State>,
}

pub(super) struct FetchSlot(Arc<FetchQueue>);

impl Drop for FetchSlot {
    fn drop(&mut self) {
        self.0.run(self.0.next());
    }
}

fn spawn_thread(work: Thread) -> io::Result<()> {
    std::thread::Builder::new()
        .name("genet-fetch".to_owned())
        .spawn(work)
        .map(|_| ())
}

impl FetchQueue {
    pub(super) fn new(limit: usize) -> Arc<Self> {
        Self::on_threads(limit, spawn_thread)
    }

    fn on_threads(limit: usize, spawn: fn(Thread) -> io::Result<()>) -> Arc<Self> {
        Arc::new(Self {
            limit,
            spawn,
            state: Mutex::default(),
        })
    }

    pub(super) fn limit(&self) -> usize {
        self.limit
    }

    pub(super) fn is_idle(&self) -> bool {
        self.lock().running == 0
    }

    pub(super) fn submit(
        self: &Arc<Self>,
        id: Option<u64>,
        work: impl FnOnce(FetchSlot) + Send + 'static,
    ) {
        if self.limit == 0 {
            return;
        }
        let mut state = self.lock();
        if state.running == self.limit {
            state.waiting.push_back((id, Box::new(work)));
            return;
        }
        state.running += 1;
        drop(state);
        self.run(Some(Box::new(work)));
    }

    pub(super) fn withdraw(&self, id: u64) {
        let mut state = self.lock();
        let place = state
            .waiting
            .iter()
            .position(|(waiting, _)| *waiting == Some(id));
        let withdrawn = place.and_then(|place| state.waiting.remove(place));
        drop(state);
        drop(withdrawn);
    }

    pub(super) fn withdraw_all(&self) {
        let withdrawn = std::mem::take(&mut self.lock().waiting);
        drop(withdrawn);
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("fetch queue mutex poisoned")
    }

    fn next(&self) -> Option<Work> {
        let mut state = self.lock();
        let next = state.waiting.pop_front();
        if next.is_none() {
            state.running -= 1;
        }
        next.map(|(_, work)| work)
    }

    fn run(self: &Arc<Self>, mut work: Option<Work>) {
        while let Some(next) = work {
            let queue = Arc::clone(self);
            if (self.spawn)(Box::new(move || next(FetchSlot(queue)))).is_ok() {
                return;
            }
            work = self.next();
        }
    }
}

#[cfg(test)]
mod tests;
