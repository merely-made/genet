use super::*;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

struct Answer(u64, Sender<(u64, bool)>, bool);

impl Answer {
    fn give(mut self) {
        self.2 = true;
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        let _ = self.1.send((self.0, self.2));
    }
}

fn submit(queue: &Arc<FetchQueue>, id: u64, answers: &Sender<(u64, bool)>, gate: Receiver<()>) {
    let answer = Answer(id, answers.clone(), false);
    queue.submit(Some(id), move |slot| {
        let _ = gate.recv();
        answer.give();
        drop(slot);
    });
}

fn next(answers: &Receiver<(u64, bool)>) -> (u64, bool) {
    answers
        .recv_timeout(Duration::from_secs(5))
        .expect("an answer")
}

#[test]
fn work_past_the_limit_waits_for_its_turn() {
    let queue = FetchQueue::new(2);
    let (answers, answered) = mpsc::channel();
    let gates = (0..5)
        .map(|id| {
            let (open, gate) = mpsc::channel();
            submit(&queue, id, &answers, gate);
            open
        })
        .collect::<Vec<_>>();
    assert_eq!(queue.lock().waiting.len(), 3);
    for id in [1, 0, 2, 3, 4] {
        gates[id].send(()).unwrap();
        assert_eq!(next(&answered), (id as u64, true));
    }
    while !queue.is_idle() {
        std::thread::yield_now();
    }
}

#[test]
fn withdrawn_work_never_runs() {
    let queue = FetchQueue::new(1);
    let (answers, answered) = mpsc::channel();
    let gates = (0..4)
        .map(|id| {
            let (open, gate) = mpsc::channel();
            submit(&queue, id, &answers, gate);
            open
        })
        .collect::<Vec<_>>();
    queue.withdraw(2);
    assert_eq!(next(&answered), (2, false));
    queue.withdraw_all();
    assert_eq!(next(&answered), (1, false));
    assert_eq!(next(&answered), (3, false));
    gates[0].send(()).unwrap();
    assert_eq!(next(&answered), (0, true));
}

#[test]
fn threads_that_cannot_start_give_their_turn_away() {
    let queue = FetchQueue::on_threads(1, |_| Err(io::Error::other("no more threads")));
    let (answers, answered) = mpsc::channel();
    for id in 0..3 {
        submit(&queue, id, &answers, mpsc::channel().1);
        assert_eq!(next(&answered), (id, false));
        assert!(queue.is_idle());
    }
}

#[test]
fn a_queue_without_room_turns_everything_away() {
    let queue = FetchQueue::new(0);
    let (answers, answered) = mpsc::channel();
    submit(&queue, 7, &answers, mpsc::channel().1);
    assert_eq!(next(&answered), (7, false));
    assert!(queue.is_idle());
}
