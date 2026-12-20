use std::f32::consts::SQRT_2;
use std::mem;
use std::ops::*;

use byte_slice_cast::*;
use euclid::default::Vector3D;
use serde::{Deserialize, Serialize};
use smallvec::{SmallVec, smallvec};

use crate::graph::{PortIndex, PortKind};
use crate::node::ChannelInterpretation;

pub const FRAMES_PER_BLOCK: Tick = Tick(128);
pub const FRAMES_PER_BLOCK_USIZE: usize = FRAMES_PER_BLOCK.0 as usize;

#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Debug)]
pub struct Tick(pub u64);

pub struct Chunk {
    pub blocks: SmallVec<[Block; 1]>,
}

impl Default for Chunk {
    fn default() -> Self {
        Chunk {
            blocks: SmallVec::new(),
        }
    }
}

impl Chunk {
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn explicit_silence() -> Self {
        let mut block = Block::default();
        block.explicit_silence();
        let blocks = smallvec![block];
        Self { blocks }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Block {
    channels: u8,
    repeat: bool,
    buffer: Vec<f32>,
}

impl Default for Block {
    fn default() -> Self {
        Block {
            channels: 1,
            repeat: false,
            buffer: Vec::new(),
        }
    }
}

impl Block {
    pub fn empty() -> Self {
        Block {
            channels: 0,
            ..Default::default()
        }
    }

    pub fn for_channels_explicit(channels: u8) -> Self {
        Block {
            channels,
            repeat: false,
            buffer: vec![0.; FRAMES_PER_BLOCK_USIZE * channels as usize],
        }
    }

    pub fn as_mut_byte_slice(&mut self) -> &mut [u8] {
        self.data_mut().as_mut_byte_slice()
    }

    pub fn for_vec(buffer: Vec<f32>) -> Self {
        assert!(buffer.len() % FRAMES_PER_BLOCK_USIZE == 0);
        Block {
            channels: (buffer.len() / FRAMES_PER_BLOCK_USIZE) as u8,
            repeat: false,
            buffer,
        }
    }

    pub fn sum(mut self, mut other: Self) -> Self {
        if self.is_silence() {
            other
        } else if other.is_silence() {
            self
        } else {
            debug_assert_eq!(self.channels, other.channels);
            if self.repeat ^ other.repeat {
                self.explicit_repeat();
                other.explicit_repeat();
            }
            debug_assert_eq!(self.buffer.len(), other.buffer.len());
            for (a, b) in self.buffer.iter_mut().zip(other.buffer.iter()) {
                *a += b
            }
            self
        }
    }

    pub fn explicit_silence(&mut self) {
        if self.buffer.is_empty() {
            self.buffer.resize(FRAMES_PER_BLOCK_USIZE, 0.);
            self.repeat = true;
        }
    }

    pub fn data_mut(&mut self) -> &mut [f32] {
        self.explicit_silence();
        &mut self.buffer
    }

    pub fn explicit_repeat(&mut self) {
        if self.repeat {
            debug_assert!(self.buffer.len() == FRAMES_PER_BLOCK_USIZE);
            if self.channels > 1 {
                let mut new = Vec::with_capacity(FRAMES_PER_BLOCK_USIZE * self.channels as usize);
                for _ in 0..self.channels {
                    new.extend(&self.buffer)
                }

                self.buffer = new;
            }
            self.repeat = false;
        } else if self.is_silence() {
            self.buffer
                .resize(FRAMES_PER_BLOCK_USIZE * self.channels as usize, 0.);
        }
    }

    pub fn data_chan_mut(&mut self, chan: u8) -> &mut [f32] {
        self.explicit_repeat();
        let start = chan as usize * FRAMES_PER_BLOCK_USIZE;
        &mut self.buffer[start..start + FRAMES_PER_BLOCK_USIZE]
    }

    #[inline]
    pub fn data_chan(&self, chan: u8) -> &[f32] {
        debug_assert!(
            !self.is_silence(),
            "data_chan doesn't work with silent buffers"
        );
        let offset = if self.repeat {
            0
        } else {
            chan as usize * FRAMES_PER_BLOCK_USIZE
        };
        &self.buffer[offset..offset + FRAMES_PER_BLOCK_USIZE]
    }

    pub fn take(&mut self) -> Block {
        let new = Block {
            channels: self.channels,
            ..Default::default()
        };
        mem::replace(self, new)
    }

    pub fn chan_count(&self) -> u8 {
        self.channels
    }

    pub fn iter(&mut self) -> FrameIterator<'_> {
        FrameIterator::new(self)
    }

    pub fn is_silence(&self) -> bool {
        self.buffer.is_empty()
    }

    pub fn is_repeat(&self) -> bool {
        self.repeat
    }

    pub fn data_chan_frame(&self, frame: usize, chan: u8) -> f32 {
        if self.is_silence() {
            0.
        } else {
            self.data_chan(chan)[frame]
        }
    }

    pub fn push_chan(&mut self, data: &[f32]) {
        assert!(!self.repeat);
        assert!(!self.is_silence() || self.channels == 0);
        assert!(data.len() == FRAMES_PER_BLOCK_USIZE);
        self.buffer.extend(data);
        self.channels += 1;
    }

    pub fn mix(&mut self, channels: u8, interpretation: ChannelInterpretation) {
        if self.channels == channels {
            return;
        }

        if self.is_silence() {
            self.channels = channels;
            return;
        }

        if interpretation == ChannelInterpretation::Discrete {

            if self.repeat && self.channels > channels {
                self.channels = channels;
            } else {
                self.resize_silence(channels);
            }
        } else {


            match (self.channels, channels) {

                (1, 2) => {
                    self.repeat(2);
                },
                (1, 4) => {
                    self.repeat(2);
                    self.resize_silence(4);
                },
                (1, 6) => {
                    let mut v = Vec::with_capacity(channels as usize * FRAMES_PER_BLOCK_USIZE);
                    v.resize(2 * FRAMES_PER_BLOCK_USIZE, 0.);
                    v.extend(&self.buffer);
                    self.buffer = v;
                    self.resize_silence(6);
                },

                (2, 4) | (2, 6) => {
                    self.resize_silence(channels);
                },

                (4, 6) => {
                    self.explicit_repeat();

                    let mut v = Vec::with_capacity(6 * FRAMES_PER_BLOCK_USIZE);
                    v.extend(&self.buffer[0..2 * FRAMES_PER_BLOCK_USIZE]);
                    v.resize(4 * FRAMES_PER_BLOCK_USIZE, 0.);
                    v.extend(&self.buffer[2 * FRAMES_PER_BLOCK_USIZE..]);
                    self.buffer = v;
                    self.channels = channels;
                },

                (2, 1) => {
                    let mut v = Vec::with_capacity(FRAMES_PER_BLOCK_USIZE);
                    for frame in 0..FRAMES_PER_BLOCK_USIZE {
                        let o =
                            0.5 * (self.data_chan_frame(frame, 0) + self.data_chan_frame(frame, 1));
                        v.push(o);
                    }
                    self.buffer = v;
                    self.channels = 1;
                    self.repeat = false;
                },
                (4, 1) => {
                    let mut v = Vec::with_capacity(FRAMES_PER_BLOCK_USIZE);
                    for frame in 0..FRAMES_PER_BLOCK_USIZE {
                        let o = 0.25
                            * (self.data_chan_frame(frame, 0)
                                + self.data_chan_frame(frame, 1)
                                + self.data_chan_frame(frame, 2)
                                + self.data_chan_frame(frame, 3));
                        v.push(o);
                    }
                    self.buffer = v;
                    self.channels = 1;
                    self.repeat = false;
                },
                (6, 1) => {
                    let mut v = Vec::with_capacity(FRAMES_PER_BLOCK_USIZE);
                    for frame in 0..FRAMES_PER_BLOCK_USIZE {
                        let o =
                            SQRT_2 * (self.data_chan_frame(frame, 0) +
                                      self.data_chan_frame(frame, 1)) +
                            self.data_chan_frame(frame, 2) +
                            0.5 * (self.data_chan_frame(frame, 4) +
                                   self.data_chan_frame(frame, 5));
                        v.push(o);
                    }
                    self.buffer = v;
                    self.channels = 1;
                    self.repeat = false;
                },

                (4, 2) => {
                    let mut v = Vec::with_capacity(2 * FRAMES_PER_BLOCK_USIZE);
                    v.resize(2 * FRAMES_PER_BLOCK_USIZE, 0.);
                    for frame in 0..FRAMES_PER_BLOCK_USIZE {
                        v[frame] =
                            0.5 * (self.data_chan_frame(frame, 0) + self.data_chan_frame(frame, 2));
                        v[frame + FRAMES_PER_BLOCK_USIZE] =
                            0.5 * (self.data_chan_frame(frame, 1) + self.data_chan_frame(frame, 3));
                    }
                    self.buffer = v;
                    self.channels = 2;
                    self.repeat = false;
                },
                (6, 2) => {
                    let mut v = Vec::with_capacity(2 * FRAMES_PER_BLOCK_USIZE);
                    v.resize(2 * FRAMES_PER_BLOCK_USIZE, 0.);
                    for frame in 0..FRAMES_PER_BLOCK_USIZE {
                        v[frame] = self.data_chan_frame(frame, 0)
                            + SQRT_2
                                * (self.data_chan_frame(frame, 2) + self.data_chan_frame(frame, 4));
                        v[frame + FRAMES_PER_BLOCK_USIZE] = self.data_chan_frame(frame, 1)
                            + SQRT_2
                                * (self.data_chan_frame(frame, 2) + self.data_chan_frame(frame, 5));
                    }
                    self.buffer = v;
                    self.channels = 2;
                    self.repeat = false;
                },

                (6, 4) => {
                    let mut v = Vec::with_capacity(6 * FRAMES_PER_BLOCK_USIZE);
                    v.resize(6 * FRAMES_PER_BLOCK_USIZE, 0.);
                    for frame in 0..FRAMES_PER_BLOCK_USIZE {
                        v[frame] = self.data_chan_frame(frame, 0)
                            + SQRT_2 * self.data_chan_frame(frame, 2);
                        v[frame + FRAMES_PER_BLOCK_USIZE] = self.data_chan_frame(frame, 1)
                            + SQRT_2 * self.data_chan_frame(frame, 2);
                        v[frame + 2 * FRAMES_PER_BLOCK_USIZE] = self.data_chan_frame(frame, 4);
                        v[frame + 3 * FRAMES_PER_BLOCK_USIZE] = self.data_chan_frame(frame, 5);
                    }
                    self.buffer = v;
                    self.channels = 4;
                    self.repeat = false;
                },

                _ => {
                    self.mix(channels, ChannelInterpretation::Discrete);
                },
            }
            debug_assert!(self.channels == channels);
        }
    }

    pub fn resize_silence(&mut self, channels: u8) {
        self.explicit_repeat();
        self.buffer
            .resize(FRAMES_PER_BLOCK_USIZE * channels as usize, 0.);
        self.channels = channels;
    }

    pub fn repeat(&mut self, channels: u8) {
        debug_assert!(self.channels == 1);
        self.channels = channels;
        if !self.is_silence() {
            self.repeat = true;
        }
    }

    pub fn interleave(&mut self) -> Vec<f32> {
        self.explicit_repeat();
        let mut vec = Vec::with_capacity(self.buffer.len());
        vec.resize(self.buffer.len(), 0.);
        for frame in 0..FRAMES_PER_BLOCK_USIZE {
            let channels = self.channels as usize;
            for chan in 0..channels {
                vec[frame * channels + chan] = self.buffer[chan * FRAMES_PER_BLOCK_USIZE + frame]
            }
        }
        vec
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    pub fn listener_data(&self, frame: Tick) -> (Vector3D<f32>, Vector3D<f32>, Vector3D<f32>) {
        let frame = frame.0 as usize;
        (
            Vector3D::new(
                self.data_chan_frame(frame, 0),
                self.data_chan_frame(frame, 1),
                self.data_chan_frame(frame, 2),
            ),
            Vector3D::new(
                self.data_chan_frame(frame, 3),
                self.data_chan_frame(frame, 4),
                self.data_chan_frame(frame, 5),
            ),
            Vector3D::new(
                self.data_chan_frame(frame, 6),
                self.data_chan_frame(frame, 7),
                self.data_chan_frame(frame, 8),
            ),
        )
    }
}

pub struct FrameIterator<'a> {
    frame: Tick,
    block: &'a mut Block,
}

impl<'a> FrameIterator<'a> {
    #[inline]
    pub fn new(block: &'a mut Block) -> Self {
        FrameIterator {
            frame: Tick(0),
            block,
        }
    }

    #[inline]
    pub fn next<'b>(&'b mut self) -> Option<FrameRef<'b>> {
        let curr = self.frame;
        if curr < FRAMES_PER_BLOCK {
            self.frame.advance();
            Some(FrameRef {
                frame: curr,
                block: self.block,
            })
        } else {
            None
        }
    }
}

pub struct FrameRef<'a> {
    frame: Tick,
    block: &'a mut Block,
}

impl<'a> FrameRef<'a> {
    #[inline]
    pub fn tick(&self) -> Tick {
        self.frame
    }

    #[inline]
    pub fn mutate_with<F>(&mut self, mut f: F)
    where
        F: FnMut(&mut f32, u8),
    {
        debug_assert!(
            !self.block.is_silence(),
            "mutate_frame_with should not be called with a silenced block, \
             call .explicit_silence() if you wish to use this"
        );
        if self.block.repeat {
            f(&mut self.block.buffer[self.frame.0 as usize], 0)
        } else {
            for chan in 0..self.block.channels {
                f(
                    &mut self.block.buffer
                        [chan as usize * FRAMES_PER_BLOCK_USIZE + self.frame.0 as usize],
                    chan,
                )
            }
        }
    }
}

impl<T: PortKind> IndexMut<PortIndex<T>> for Chunk {
    fn index_mut(&mut self, i: PortIndex<T>) -> &mut Block {
        if let PortIndex::Port(i) = i {
            &mut self.blocks[i as usize]
        } else {
            panic!("attempted to index chunk with param")
        }
    }
}

impl<T: PortKind> Index<PortIndex<T>> for Chunk {
    type Output = Block;
    fn index(&self, i: PortIndex<T>) -> &Block {
        if let PortIndex::Port(i) = i {
            &self.blocks[i as usize]
        } else {
            panic!("attempted to index chunk with param")
        }
    }
}

impl Add<Tick> for Tick {
    type Output = Tick;
    fn add(self, other: Tick) -> Self {
        self + other.0
    }
}

impl AddAssign for Tick {
    fn add_assign(&mut self, other: Tick) {
        *self = *self + other
    }
}

impl Sub<Tick> for Tick {
    type Output = Tick;
    fn sub(self, other: Tick) -> Self {
        self - other.0
    }
}

impl Add<u64> for Tick {
    type Output = Tick;
    fn add(self, other: u64) -> Self {
        Tick(self.0 + other)
    }
}

impl Sub<u64> for Tick {
    type Output = Tick;
    fn sub(self, other: u64) -> Self {
        Tick(self.0 - other)
    }
}

impl Div<f64> for Tick {
    type Output = f64;
    fn div(self, other: f64) -> f64 {
        self.0 as f64 / other
    }
}

impl Tick {
    pub const FRAMES_PER_BLOCK: Tick = FRAMES_PER_BLOCK;
    const EPSILON: f64 = 1e-7;
    pub fn from_time(time: f64, rate: f32) -> Tick {
        Tick((time * rate as f64 - Tick::EPSILON).ceil() as u64)
    }

    pub fn advance(&mut self) {
        self.0 += 1;
    }
}
