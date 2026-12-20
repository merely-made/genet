use std::num::NonZeroU32;
use std::sync::mpsc::Sender;

#[derive(PartialEq, Eq, Hash, Debug, Clone, Copy)]
pub struct ClientContextId(u32, NonZeroU32);

impl ClientContextId {
    pub fn build(a: u32, b: u32) -> ClientContextId {
        ClientContextId(a, NonZeroU32::new(b).unwrap())
    }
}

#[derive(Debug)]
pub struct MediaInstanceError;

impl std::fmt::Display for MediaInstanceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "MediaInstanceError")
    }
}

impl std::error::Error for MediaInstanceError {}

pub trait MediaInstance: Send {
    fn get_id(&self) -> usize;
    fn mute(&self, val: bool) -> Result<(), MediaInstanceError>;
    fn suspend(&self) -> Result<(), MediaInstanceError>;
    fn resume(&self) -> Result<(), MediaInstanceError>;
}

pub enum BackendMsg {
    Shutdown {
        context: ClientContextId,
        id: usize,
        tx_ack: Sender<()>,
    },
}
