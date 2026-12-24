use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use genet_host_api::{ResourceFetchEvent, ResourceFetchSink, ResourceFetchStream, ResourceRequest};
use tokio::sync::{Semaphore, mpsc};
use tokio::time::Instant;

use super::{NativeFetchFailure, RemoteFetcher, response_metadata};

pub(super) const MAX_STREAM_CHUNK: usize = 16 * 1024;

struct RemoteStream {
    demand: mpsc::Sender<()>,
    task: tokio::task::AbortHandle,
}

impl ResourceFetchStream for RemoteStream {
    fn request_chunk(&self) {
        let _ = self.demand.try_send(());
    }
}

impl Drop for RemoteStream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Network {
    turns: Arc<Semaphore>,
    permits: Arc<Semaphore>,
    time_left: Duration,
}

impl Network {
    async fn wait_for<T>(
        &mut self,
        work: impl Future<Output = T>,
    ) -> Result<T, NativeFetchFailure> {
        let closed = |_| NativeFetchFailure::NoAdmissionCapacity;
        let _turn = self.turns.acquire().await.map_err(closed)?;
        let _permit = self.permits.acquire().await.map_err(closed)?;
        let start = Instant::now();
        let result = tokio::time::timeout(self.time_left, work).await;
        self.time_left = self.time_left.saturating_sub(start.elapsed());
        result.map_err(|_| NativeFetchFailure::Deadline)
    }
}

impl RemoteFetcher {
    pub(super) fn start_streaming(
        &self,
        request: &ResourceRequest,
        deliver: ResourceFetchSink,
    ) -> Arc<dyn ResourceFetchStream> {
        let (demand, mut pulls) = mpsc::channel(1);
        let context = Arc::clone(&self.context);
        let policy = self.policy;
        let mut network = Network {
            turns: Arc::clone(&self.stream_turns),
            permits: Arc::clone(&self.permits),
            time_left: policy.timeout,
        };
        let wire = netfetcher::Request::from_host(request);
        let requested_url = request.url.clone();
        let head = request.method.eq_ignore_ascii_case("HEAD");
        let task = self.runtime.spawn(async move {
            let mut started = false;
            let result = async {
                if policy.max_concurrent_fetches == 0 {
                    return Err(NativeFetchFailure::NoAdmissionCapacity);
                }
                let wire = wire.ok_or(NativeFetchFailure::InvalidRequest)?;
                let mut response = network.wait_for(netfetcher::fetch(wire, &context)).await?;
                if response.is_network_error() {
                    return Err(NativeFetchFailure::Network);
                }
                let metadata = response_metadata(&response, &requested_url);
                if head || matches!(metadata.status, 101 | 103 | 204 | 205 | 304) {
                    deliver(ResourceFetchEvent::Settle(Some(metadata)));
                    return Ok(());
                }

                deliver(ResourceFetchEvent::Start(metadata));
                started = true;
                let mut total = 0;
                let mut remaining = None;
                while pulls.recv().await.is_some() {
                    let mut bytes = match remaining.take() {
                        Some(bytes) => bytes,
                        None => loop {
                            match network.wait_for(response.body.next_chunk()).await? {
                                None => {
                                    deliver(ResourceFetchEvent::Close);
                                    return Ok(());
                                },
                                Some(Err(_)) => return Err(NativeFetchFailure::Body),
                                Some(Ok(bytes)) if bytes.is_empty() => continue,
                                Some(Ok(bytes)) => {
                                    if bytes.len() > policy.max_response_bytes - total {
                                        return Err(NativeFetchFailure::ResponseTooLarge);
                                    }
                                    total += bytes.len();
                                    break bytes;
                                },
                            }
                        },
                    };
                    let chunk = bytes.split_to(bytes.len().min(MAX_STREAM_CHUNK));
                    if !bytes.is_empty() {
                        remaining = Some(bytes);
                    }
                    deliver(ResourceFetchEvent::Chunk(chunk.to_vec()));
                }
                Ok(())
            }
            .await;
            if result.is_err() {
                deliver(if started {
                    ResourceFetchEvent::Error
                } else {
                    ResourceFetchEvent::Settle(None)
                });
            }
        });
        Arc::new(RemoteStream {
            demand,
            task: task.abort_handle(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const LIMIT: Duration = Duration::from_secs(5);

    fn block_on<T>(work: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(work)
    }

    fn network(turns: &Arc<Semaphore>, permits: &Arc<Semaphore>) -> Network {
        Network {
            turns: Arc::clone(turns),
            permits: Arc::clone(permits),
            time_left: LIMIT,
        }
    }

    #[test]
    fn a_blocking_fetch_passes_streams_that_wait_for_their_turn() {
        let (turns, permits) = (Arc::new(Semaphore::new(1)), Arc::new(Semaphore::new(1)));
        let order = RefCell::new(Vec::new());
        let stream = |name| {
            let mut network = network(&turns, &permits);
            let order = &order;
            async move {
                let work = async {
                    order.borrow_mut().push(name);
                    tokio::task::yield_now().await;
                };
                network.wait_for(work).await.unwrap();
            }
        };
        let blocking = async {
            let _permit = permits.acquire().await.unwrap();
            order.borrow_mut().push("script");
        };
        block_on(async {
            tokio::join!(stream("first"), stream("second"), stream("third"), blocking)
        });
        assert_eq!(*order.borrow(), ["first", "script", "second", "third"]);
    }

    #[test]
    fn only_time_on_the_network_counts_against_the_deadline() {
        let (turns, permits) = (Arc::new(Semaphore::new(1)), Arc::new(Semaphore::new(1)));
        let mut network = network(&turns, &permits);
        let wait = Duration::from_millis(60);
        block_on(async {
            let held = Arc::clone(&permits).acquire_owned().await.unwrap();
            let release = async {
                tokio::time::sleep(wait).await;
                drop(held);
            };
            let (result, ()) = tokio::join!(network.wait_for(async {}), release);
            result.unwrap();
            assert!(LIMIT - network.time_left < wait);
            network.time_left = Duration::from_millis(1);
            let result = network.wait_for(std::future::pending::<()>()).await;
            assert_eq!(result, Err(NativeFetchFailure::Deadline));
        });
    }
}
