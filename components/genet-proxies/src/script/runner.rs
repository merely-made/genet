use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use genet_wire::network::NameFinder;
use tokio::sync::oneshot;

use super::boa::Script;
use super::helpers::Names;

const PATIENCE: Duration = Duration::from_secs(10);
const STACK: usize = 8 * 1024 * 1024;
const TOO_SLOW: &str = "it takes too long";

#[derive(Clone)]
pub(super) struct Runner {
    questions: mpsc::Sender<Question>,
    is_stuck: Arc<AtomicBool>,
}

struct Question {
    url: String,
    host: String,
    answer: oneshot::Sender<Result<String, String>>,
}

impl Runner {
    pub(super) async fn start(
        text: String,
        names: Option<Arc<dyn NameFinder>>,
    ) -> Result<Self, String> {
        let (questions, asked) = mpsc::channel::<Question>();
        let (ready, is_ready) = oneshot::channel();
        let names = Names::new(names, tokio::runtime::Handle::current());
        let work = move || {
            let mut script = match Script::new(&text, names) {
                Ok(script) => script,
                Err(fault) => {
                    let _ = ready.send(Err(fault));
                    return;
                },
            };
            if ready.send(Ok(())).is_err() {
                return;
            }
            for question in asked {
                let answer = script.find(&question.url, &question.host);
                let _ = question.answer.send(answer);
            }
        };
        std::thread::Builder::new()
            .name("proxy-script".to_owned())
            .stack_size(STACK)
            .spawn(work)
            .map_err(|error| error.to_string())?;
        match tokio::time::timeout(PATIENCE, is_ready).await {
            Ok(Ok(started)) => started.map(|()| Self {
                questions,
                is_stuck: Arc::default(),
            }),
            Ok(Err(_)) => Err("it stopped without a word".to_owned()),
            Err(_) => Err(TOO_SLOW.to_owned()),
        }
    }

    pub(super) fn answers(&self) -> bool {
        !self.is_stuck.load(Ordering::Relaxed)
    }

    pub(super) async fn find(&self, url: String, host: &str) -> Result<String, String> {
        if !self.answers() {
            return Err(TOO_SLOW.to_owned());
        }
        let (answer, answered) = oneshot::channel();
        let host = host.trim_matches(['[', ']']).to_owned();
        let question = Question { url, host, answer };
        let gone = || "it stopped without a word".to_owned();
        self.questions.send(question).map_err(|_| gone())?;
        match tokio::time::timeout(PATIENCE, answered).await {
            Ok(answer) => answer.map_err(|_| gone())?,
            Err(_) => {
                self.is_stuck.store(true, Ordering::Relaxed);
                Err(TOO_SLOW.to_owned())
            },
        }
    }
}
