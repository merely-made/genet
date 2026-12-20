use std::net::SocketAddr;
use std::time::{Duration, Instant};

use bytes::BytesMut;
use rtc::peer_connection::RTCPeerConnection;
use rtc::peer_connection::event::RTCPeerConnectionEvent;
use rtc::peer_connection::message::TaggedRTCMessage;
use rtc::peer_connection::state::RTCPeerConnectionState;
use rtc::peer_connection::transport::{
    CandidateConfig, CandidateHostConfig, RTCDtlsTransportState, RTCIceCandidate,
};
use rtc::sansio::Protocol;
use rtc::shared::{TaggedBytesMut, TransportContext, TransportProtocol};
#[cfg(feature = "udp")]
use tokio::net::UdpSocket;

mod discovery;
use discovery::Discovery;
pub use discovery::{DiscoveryConfig, NamedServer, Server};

mod socket;
use socket::Socket;

#[derive(Clone, Copy, Debug)]
pub struct IoLimits {
    pub datagram_bytes: usize,
    pub packets_per_turn: usize,
    pub timer_floor: Duration,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid RTC UDP host configuration: {0}")]
    Configuration(&'static str),
    #[error("RTC datagram has {actual} bytes, exceeding the {limit}-byte host limit")]
    DatagramLimit {
        actual: usize,
        limit: usize,
    },
    #[error("RTC packet does not belong to this UDP socket")]
    Route {
        transport: TransportContext,
    },
    #[error("RTC relay transaction failed")]
    RelayUnavailable,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Protocol(#[from] rtc::shared::error::Error),
}

pub enum Output {
    GatheringError {
        url: String,
        code: u16,
    },
    Event(RTCPeerConnectionEvent),
    Message(TaggedRTCMessage),
    Progress,
    Deadline,
    Closed,
}

#[derive(Clone, Copy, Debug)]
pub enum ReadInterest {
    All,
    MediaOnly,
    EventsOnly,
}

pub struct UdpPeer {
    core: RTCPeerConnection,
    socket: Socket,
    local_addr: SocketAddr,
    limits: IoLimits,
    buffer: Vec<u8>,
    pending: Option<TaggedBytesMut>,
    pending_socket: Option<TaggedBytesMut>,
    discovery: Option<Discovery>,
    closed: bool,
    released: bool,
    last_timeout: Instant,
}

impl UdpPeer {
    #[cfg(feature = "udp")]
    pub async fn bind(
        core: RTCPeerConnection,
        bind: SocketAddr,
        limits: IoLimits,
    ) -> Result<Self, Error> {
        Self::validate(bind, limits)?;
        let socket = Socket::Async(UdpSocket::bind(bind).await?);
        Self::from_socket(core, socket, limits, None)
    }

    pub fn bind_host(
        core: RTCPeerConnection,
        bind: SocketAddr,
        limits: IoLimits,
    ) -> Result<Self, Error> {
        Self::validate(bind, limits)?;
        let socket = std::net::UdpSocket::bind(bind)?;
        socket.set_nonblocking(true)?;
        Self::from_socket(core, Socket::Host(socket), limits, None)
    }

    pub fn bind_host_with_discovery(
        core: RTCPeerConnection,
        bind: SocketAddr,
        limits: IoLimits,
        discovery: DiscoveryConfig,
    ) -> Result<Self, Error> {
        Self::validate(bind, limits)?;
        let socket = std::net::UdpSocket::bind(bind)?;
        socket.set_nonblocking(true)?;
        Self::from_socket(core, Socket::Host(socket), limits, Some(discovery))
    }

    #[cfg(feature = "udp")]
    pub async fn bind_with_discovery(
        core: RTCPeerConnection,
        bind: SocketAddr,
        limits: IoLimits,
        discovery: DiscoveryConfig,
    ) -> Result<Self, Error> {
        Self::validate(bind, limits)?;
        let socket = Socket::Async(UdpSocket::bind(bind).await?);
        Self::from_socket(core, socket, limits, Some(discovery))
    }

    fn validate(bind: SocketAddr, limits: IoLimits) -> Result<(), Error> {
        if bind.ip().is_unspecified() {
            return Err(Error::Configuration(
                "a concrete local IP address is required",
            ));
        }
        if !(1..=65_535).contains(&limits.datagram_bytes)
            || limits.packets_per_turn == 0
            || limits.timer_floor.is_zero()
        {
            return Err(Error::Configuration(
                "nonzero packet, datagram and timer budgets are required",
            ));
        }
        Ok(())
    }

    fn from_socket(
        mut core: RTCPeerConnection,
        socket: Socket,
        limits: IoLimits,
        discovery: Option<DiscoveryConfig>,
    ) -> Result<Self, Error> {
        let local_addr = socket.local_addr()?;
        let discovery = discovery
            .map(|c| Discovery::new(local_addr, c))
            .transpose()?;
        if !discovery.as_ref().is_some_and(Discovery::relay_only) {
            let candidate = CandidateHostConfig {
                base_config: CandidateConfig {
                    network: "udp".into(),
                    address: local_addr.ip().to_string(),
                    port: local_addr.port(),
                    component: 1,
                    ..Default::default()
                },
                ..Default::default()
            }
            .new_candidate_host()?;
            core.add_local_candidate(RTCIceCandidate::from(&candidate).to_json()?)?;
        }
        Ok(Self {
            core,
            socket,
            local_addr,
            limits,
            buffer: vec![0; 65_536],
            pending: None,
            pending_socket: None,
            discovery,
            closed: false,
            released: false,
            last_timeout: Instant::now(),
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn core(&self) -> &RTCPeerConnection {
        &self.core
    }

    pub fn core_mut(&mut self) -> &mut RTCPeerConnection {
        &mut self.core
    }

    pub fn finish_host_candidates(&mut self) -> Result<(), Error> {
        if let Some(discovery) = &mut self.discovery {
            discovery.start(self.local_addr, Instant::now())?;
            discovery.advance(&mut self.core, self.local_addr)?;
        } else {
            self.core.add_local_candidate(Default::default())?;
        }
        Ok(())
    }

    pub fn restart_gathering(&mut self) -> Result<(), Error> {
        if self.closed {
            return Err(Error::Configuration("cannot gather on a closed peer"));
        }
        if let Some(discovery) = &mut self.discovery {
            discovery.restart(self.local_addr, Instant::now())?;
            discovery.advance(&mut self.core, self.local_addr)?;
        } else {
            self.core.add_local_candidate(Default::default())?;
        }
        Ok(())
    }

    pub fn close(&mut self) -> Result<(), Error> {
        self.core.close()?;
        self.closed = true;
        if let Some(discovery) = &mut self.discovery {
            discovery.cancel_resolution();
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<bool, Error> {
        let mut sent = false;
        for _ in 0..self.limits.packets_per_turn {
            if self.pending_socket.is_none() {
                self.pending_socket = self.discovery.as_mut().and_then(Discovery::poll_write);
            }
            if self.pending_socket.is_none() {
                if self.pending.is_none() {
                    self.pending = self.core.poll_write();
                }
                let Some(packet) = self.pending.as_ref() else {
                    if self.closed {
                        self.release_allocations();
                    }
                    return Ok(sent);
                };
                if packet.transport.transport_protocol != TransportProtocol::UDP {
                    return Err(Error::Route {
                        transport: packet.transport,
                    });
                }
                if packet.message.len() > self.limits.datagram_bytes {
                    return Err(Error::DatagramLimit {
                        actual: packet.message.len(),
                        limit: self.limits.datagram_bytes,
                    });
                }
                if let Some(discovery) = &mut self.discovery {
                    let relay = discovery.is_relay(packet.transport.local_addr);
                    let routed = discovery.route(packet, self.local_addr)?;
                    if relay {
                        if !routed {
                            return Ok(sent);
                        }
                        self.pending = None;
                        sent = true;
                        continue;
                    }
                } else if packet.transport.local_addr != self.local_addr {
                    return Err(Error::Route {
                        transport: packet.transport,
                    });
                }
                self.pending_socket = self.pending.take();
            }
            let packet = self.pending_socket.as_ref().expect("pending socket packet");
            if packet.message.len() > self.limits.datagram_bytes {
                return Err(Error::DatagramLimit {
                    actual: packet.message.len(),
                    limit: self.limits.datagram_bytes,
                });
            }
            match self
                .socket
                .send(&packet.message, packet.transport.peer_addr)
            {
                Ok(size) if size == packet.message.len() => {
                    self.pending_socket = None;
                    sent = true;
                }
                Ok(_) => {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::WriteZero,
                        "short UDP send",
                    )
                    .into());
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return Ok(sent),
                Err(error) => {
                    if self
                        .discovery
                        .as_mut()
                        .is_some_and(|d| d.send_failed(packet.transport.peer_addr, Instant::now()))
                    {
                        self.pending_socket = None;
                        sent = true;
                        continue;
                    }
                    return Err(error.into());
                }
            }
        }
        Ok(sent)
    }

    pub fn next_deadline(&mut self) -> Option<Instant> {
        if self.closed {
            return None;
        }
        let floor = self.last_timeout.checked_add(self.limits.timer_floor);
        self.core
            .poll_timeout()
            .into_iter()
            .chain(self.discovery.as_mut().and_then(Discovery::next_deadline))
            .min()
            .map(|time| floor.map_or(time, |floor| time.max(floor)))
    }

    pub fn poll(
        &mut self,
        deadline: Instant,
        interest: ReadInterest,
    ) -> Result<Option<Output>, Error> {
        let now = Instant::now();
        if now >= deadline {
            return Ok(Some(Output::Deadline));
        }
        let mut progress = self.flush()?;
        if self.next_deadline().is_some_and(|time| time <= now) {
            self.core.handle_timeout(now)?;
            if let Some(discovery) = &mut self.discovery {
                discovery.timeout(now)?;
            }
            self.last_timeout = now;
            progress = true;
        }
        if let Some(discovery) = &mut self.discovery {
            discovery.advance(&mut self.core, self.local_addr)?;
            if let Some(url) = discovery.poll_error() {
                return Ok(Some(Output::GatheringError { url, code: 701 }));
            }
        }
        if let Some(event) = self.core.poll_event() {
            if matches!(
                &event,
                RTCPeerConnectionEvent::OnConnectionStateChangeEvent(
                    RTCPeerConnectionState::Closed
                )
            ) {
                self.closed = true;
            }
            return Ok(Some(Output::Event(event)));
        }
        let message = match interest {
            ReadInterest::All => self.core.poll_read(),
            ReadInterest::MediaOnly => self.core.poll_media_read(),
            ReadInterest::EventsOnly => None,
        };
        if let Some(message) = message {
            return Ok(Some(Output::Message(message)));
        }
        let remote_closed = self
            .core
            .sctp()
            .is_some_and(|sctp| sctp.transport().state() == RTCDtlsTransportState::Closed);
        if (self.closed || remote_closed) && self.pending.is_none() {
            self.release_allocations();
            self.closed = true;
            return Ok(Some(Output::Closed));
        }
        match self.socket.receive(&mut self.buffer) {
            Ok((size, peer_addr)) => {
                if size > self.limits.datagram_bytes {
                    return Err(Error::DatagramLimit {
                        actual: size,
                        limit: self.limits.datagram_bytes,
                    });
                }
                let packet = TaggedBytesMut {
                    now: Instant::now(),
                    transport: TransportContext {
                        local_addr: self.local_addr,
                        peer_addr,
                        transport_protocol: TransportProtocol::UDP,
                        ecn: None,
                    },
                    message: BytesMut::from(&self.buffer[..size]),
                };
                let packet = if let Some(discovery) = &mut self.discovery {
                    discovery.read(packet)?
                } else {
                    Some(packet)
                };
                if let Some(packet) = packet {
                    self.core.handle_read(packet)?;
                }
                progress = true;
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionRefused
                ) && self
                    .discovery
                    .as_ref()
                    .is_some_and(Discovery::gathering_pending) =>
            {
                progress = true;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(progress.then_some(Output::Progress))
    }

    #[cfg(feature = "udp")]
    pub async fn next(&mut self, deadline: Instant) -> Result<Output, Error> {
        self.next_with_interest(deadline, ReadInterest::All).await
    }

    #[cfg(feature = "udp")]
    pub async fn next_with_interest(
        &mut self,
        deadline: Instant,
        interest: ReadInterest,
    ) -> Result<Output, Error> {
        loop {
            if let Some(output) = self.poll(deadline, interest)? {
                if matches!(&output, Output::Progress) {
                    tokio::task::yield_now().await;
                }
                return Ok(output);
            }
            let wake = self.next_deadline().unwrap_or(deadline).min(deadline);
            self.socket
                .wait(wake, self.pending_socket.is_some(), self.limits.timer_floor)
                .await?;
        }
    }

    fn release_allocations(&mut self) {
        if self.released {
            return;
        }
        self.released = true;
        if let Some(discovery) = &mut self.discovery {
            discovery.close();
            while let Some(packet) = discovery.poll_write() {
                let _ = self
                    .socket
                    .send(&packet.message, packet.transport.peer_addr);
            }
        }
    }
}

impl Drop for UdpPeer {
    fn drop(&mut self) {
        self.release_allocations();
    }
}
