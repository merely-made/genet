use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use futures_util::Stream;
use tokio::runtime::{Handle, Id};

use super::{Outcome, Sender, ask, certified_name, connect, with_probes};
use crate::network::NameFinder;
use crate::{BodyStream, H3Route, WireRequest};

const UNUSED_LIMIT: Duration = Duration::from_secs(60);
const FIRST_REST: Duration = Duration::from_secs(5 * 60);
const LONGEST_REST: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct LinkName {
    runtime: Id,
    certified: String,
    route: H3Route,
}

enum Link {
    Opening(u64),
    Open(Open),
    Resting { until: Instant, rest: Duration },
}

#[derive(Clone)]
struct Open {
    serial: u64,
    connection: quinn::Connection,
    sender: Sender,
    used: Instant,
    _in_use: Arc<()>,
}

type Held = Arc<Mutex<HashMap<LinkName, Link>>>;

pub struct H3Links {
    config: quinn::ClientConfig,
    held: Held,
    serials: AtomicU64,
}

fn links(held: &Held) -> MutexGuard<'_, HashMap<LinkName, Link>> {
    held.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl H3Links {
    pub fn new(config: quinn::ClientConfig) -> Self {
        Self {
            config: with_probes(config),
            held: Held::default(),
            serials: AtomicU64::new(0),
        }
    }

    pub fn forget(&self) {
        links(&self.held).clear();
    }

    pub(crate) async fn exchange(
        &self,
        request: &WireRequest,
        route: &H3Route,
        names: Option<&Arc<dyn NameFinder>>,
    ) -> Outcome {
        let Some(name) = LinkName::of(request, route) else {
            return Outcome::Unsent;
        };
        let Some(mut open) = self.open(&name, names) else {
            return Outcome::Unsent;
        };
        let refusal = match ask(&mut open.sender, request, &name.route).await {
            Ok(mut response) => {
                response.body = Box::pin(HeldBody {
                    body: response.body,
                    _open: open,
                });
                return Outcome::Answered(response);
            },
            Err(refusal) => refusal,
        };
        if !refusal.orderly {
            self.rest(&name, open.serial);
        }
        if refusal.unprocessed || request.method.is_safe() {
            Outcome::Unsent
        } else {
            Outcome::Lost
        }
    }

    fn open(&self, name: &LinkName, names: Option<&Arc<dyn NameFinder>>) -> Option<Open> {
        let now = Instant::now();
        let mut held = links(&self.held);
        let rest = match held.get_mut(name) {
            Some(Link::Open(open)) if open.connection.close_reason().is_none() => {
                open.used = now;
                return Some(open.clone());
            },
            Some(Link::Opening(_)) => return None,
            Some(Link::Resting { until, .. }) if *until > now => return None,
            Some(Link::Resting { rest, .. }) => (*rest * 2).min(LONGEST_REST),
            Some(Link::Open(_)) | None => FIRST_REST,
        };
        let serial = self.serials.fetch_add(1, Ordering::Relaxed);
        held.retain(|_, link| !link.rested_long_ago(now));
        held.insert(name.clone(), Link::Opening(serial));
        let keeper = Keeper {
            name: name.clone(),
            serial,
            rest,
            held: self.held.clone(),
            names: names.cloned(),
        };
        tokio::spawn(keeper.keep(self.config.clone()));
        None
    }

    fn rest(&self, name: &LinkName, serial: u64) {
        let mut held = links(&self.held);
        if held.get(name).is_some_and(|link| link.is(serial)) {
            held.insert(name.clone(), Link::resting(FIRST_REST));
        }
    }
}

impl LinkName {
    fn of(request: &WireRequest, route: &H3Route) -> Option<Self> {
        Some(Self {
            runtime: Handle::try_current().ok()?.id(),
            certified: certified_name(&request.url)?,
            route: route.clone(),
        })
    }
}

impl Link {
    fn is(&self, serial: u64) -> bool {
        match self {
            Self::Opening(held) => *held == serial,
            Self::Open(open) => open.serial == serial,
            Self::Resting { .. } => false,
        }
    }

    fn resting(rest: Duration) -> Self {
        Self::Resting {
            until: Instant::now() + rest,
            rest,
        }
    }

    fn rested_long_ago(&self, now: Instant) -> bool {
        matches!(self, Self::Resting { until, rest } if now > *until + *rest)
    }
}

struct HeldBody {
    body: BodyStream,
    _open: Open,
}

impl Stream for HeldBody {
    type Item = <BodyStream as Stream>::Item;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.body.as_mut().poll_next(cx)
    }
}

struct Keeper {
    name: LinkName,
    serial: u64,
    rest: Duration,
    held: Held,
    names: Option<Arc<dyn NameFinder>>,
}

impl Keeper {
    async fn keep(self, config: quinn::ClientConfig) {
        let LinkName {
            certified, route, ..
        } = &self.name;
        let opened = connect(&config, certified, route, self.names.as_deref()).await;
        let Some((endpoint, connection, mut driver, sender)) = opened else {
            self.change(|| Link::resting(self.rest));
            return;
        };
        let in_use = Arc::new(());
        self.change(|| {
            Link::Open(Open {
                serial: self.serial,
                connection,
                sender,
                used: Instant::now(),
                _in_use: in_use.clone(),
            })
        });
        let closed = std::future::poll_fn(|cx| driver.poll_close(cx));
        tokio::pin!(closed);
        let end = loop {
            tokio::select! {
                end = &mut closed => break end,
                () = tokio::time::sleep(UNUSED_LIMIT / 4) => {
                    if self.is_unused(&in_use) {
                        self.leave();
                    }
                },
            }
        };
        if !end.is_h3_no_error() {
            self.change(|| Link::resting(FIRST_REST));
        }
        self.leave();
        endpoint.wait_idle().await;
    }

    fn change(&self, link: impl FnOnce() -> Link) {
        let mut held = links(&self.held);
        if held.get(&self.name).is_some_and(|now| now.is(self.serial)) {
            held.insert(self.name.clone(), link());
        }
    }

    fn is_unused(&self, in_use: &Arc<()>) -> bool {
        match links(&self.held).get(&self.name) {
            Some(Link::Open(open)) if open.serial == self.serial => {
                open.used.elapsed() > UNUSED_LIMIT && Arc::strong_count(in_use) <= 2
            },
            _ => false,
        }
    }

    fn leave(&self) {
        let mut held = links(&self.held);
        if held.get(&self.name).is_some_and(|now| now.is(self.serial)) {
            held.remove(&self.name);
        }
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.leave();
    }
}
