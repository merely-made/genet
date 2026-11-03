// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: Apache-2.0 OR MIT

use alloc::{sync::Arc, vec::Vec};
use core::{
    fmt,
    ops::{Deref, DerefMut},
};

#[cfg(feature = "shared-buffer-observe")]
mod observe {
    use core::sync::atomic::{AtomicUsize, Ordering};
    pub(super) static COUNTS: [AtomicUsize; 10] = [const { AtomicUsize::new(0) }; 10];
    pub(super) fn add(index: usize, value: usize) {
        COUNTS[index].fetch_add(value, Ordering::Relaxed);
    }
    pub(super) fn get(index: usize) -> usize {
        COUNTS[index].load(Ordering::Relaxed)
    }
    pub(super) fn reset() {
        for c in &COUNTS {
            c.store(0, Ordering::Relaxed);
        }
    }
}
#[cfg(feature = "shared-buffer-observe")]
#[derive(Debug)]
pub struct Observations {
    pub conversions: usize,
    pub converted_capacity_bytes: usize,
    pub shared_clones: usize,
    pub deep_clones: usize,
    pub deep_clone_bytes: usize,
    pub detachments: usize,
    pub detached_bytes: usize,
    pub unique_clears: usize,
    pub aliased_clears: usize,
    pub aliased_clear_capacity_bytes: usize,
}
#[cfg(feature = "shared-buffer-observe")]
pub fn observations() -> Observations {
    Observations {
        conversions: observe::get(0),
        converted_capacity_bytes: observe::get(1),
        shared_clones: observe::get(2),
        deep_clones: observe::get(3),
        deep_clone_bytes: observe::get(4),
        detachments: observe::get(5),
        detached_bytes: observe::get(6),
        unique_clears: observe::get(7),
        aliased_clears: observe::get(8),
        aliased_clear_capacity_bytes: observe::get(9),
    }
}
#[cfg(feature = "shared-buffer-observe")]
pub fn reset_observations() {
    observe::reset();
}

pub(crate) enum Buffer<T> {
    Owned(Vec<T>),
    Shared(Arc<Vec<T>>),
}

impl<T> Default for Buffer<T> {
    fn default() -> Self {
        Self::Owned(Vec::new())
    }
}
impl<T: Clone> Clone for Buffer<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Owned(v) => {
                #[cfg(feature = "shared-buffer-observe")]
                {
                    observe::add(3, 1);
                    observe::add(4, v.len().saturating_mul(size_of::<T>()));
                }
                Self::Owned(v.clone())
            },
            Self::Shared(v) => {
                #[cfg(feature = "shared-buffer-observe")]
                observe::add(2, 1);
                Self::Shared(Arc::clone(v))
            },
        }
    }
}
impl<T: PartialEq> PartialEq for Buffer<T> {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}
impl<T: fmt::Debug> fmt::Debug for Buffer<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}
impl<T> Deref for Buffer<T> {
    type Target = Vec<T>;
    fn deref(&self) -> &Vec<T> {
        match self {
            Self::Owned(v) => v,
            Self::Shared(v) => v,
        }
    }
}
impl<T: Clone> DerefMut for Buffer<T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        match self {
            Self::Owned(v) => v,
            Self::Shared(v) => {
                #[cfg(feature = "shared-buffer-observe")]
                if Arc::strong_count(v) > 1 {
                    observe::add(5, 1);
                    observe::add(6, v.len().saturating_mul(size_of::<T>()));
                }
                Arc::make_mut(v)
            },
        }
    }
}
impl<'a, T: Clone> IntoIterator for &'a mut Buffer<T> {
    type Item = &'a mut T;
    type IntoIter = core::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}
impl<T> Buffer<T> {
    pub(super) fn share(&mut self) {
        if matches!(self, Self::Owned(v) if !v.is_empty()) {
            let Self::Owned(v) = core::mem::take(self) else {
                unreachable!()
            };
            #[cfg(feature = "shared-buffer-observe")]
            {
                observe::add(0, 1);
                observe::add(1, v.capacity().saturating_mul(size_of::<T>()));
            }
            *self = Self::Shared(Arc::new(v));
        }
    }
    pub(super) fn clear_reusing_capacity(&mut self) {
        let old = core::mem::take(self);
        let mut vec = match old {
            Self::Owned(v) => v,
            Self::Shared(v) => match Arc::try_unwrap(v) {
                Ok(v) => {
                    #[cfg(feature = "shared-buffer-observe")]
                    observe::add(7, 1);
                    v
                },
                Err(v) => {
                    #[cfg(feature = "shared-buffer-observe")]
                    {
                        observe::add(8, 1);
                        observe::add(9, v.capacity().saturating_mul(size_of::<T>()));
                    }
                    Vec::with_capacity(v.capacity())
                },
            },
        };
        vec.clear();
        *self = Self::Owned(vec);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nonempty_buffers_share_without_changing_values() {
        let mut buffer = Buffer::Owned(alloc::vec![1, 2, 3]);
        buffer.share();
        assert!(matches!(buffer, Buffer::Shared(_)));
        assert_eq!(buffer.as_slice(), [1, 2, 3]);
    }
    #[test]
    fn value_comparison_and_debug_match_vec_in_both_modes() {
        let owned = Buffer::Owned(alloc::vec![1.0_f32, f32::NAN]);
        let mut shared = owned.clone();
        shared.share();
        assert_ne!(owned, owned);
        assert_ne!(shared, shared);
        assert_eq!(
            alloc::format!("{:?}", shared),
            alloc::format!("{:?}", &*owned)
        );
        assert_eq!(
            alloc::format!("{:#?}", shared),
            alloc::format!("{:#?}", &*owned)
        );
    }
    #[test]
    fn mutation_detaches_only_the_mutated_copy() {
        let mut a = Buffer::Owned(alloc::vec![1, 2, 3]);
        a.share();
        let mut b = a.clone();
        b[0] = 4;
        assert_eq!(a.as_slice(), [1, 2, 3]);
        assert_eq!(b.as_slice(), [4, 2, 3]);
        a[1] = 5;
        assert_eq!(b.as_slice(), [4, 2, 3]);
    }
    #[test]
    fn clear_reuses_unique_capacity_and_aliased_clear_does_not_clone_contents() {
        use core::sync::atomic::{AtomicUsize, Ordering};
        static CLONES: AtomicUsize = AtomicUsize::new(0);
        #[derive(Debug)]
        struct Counted(u64);
        impl Clone for Counted {
            fn clone(&self) -> Self {
                CLONES.fetch_add(1, Ordering::SeqCst);
                Self(self.0)
            }
        }
        let mut vec = Vec::with_capacity(12);
        vec.push(Counted(42));
        let mut a = Buffer::Owned(vec);
        a.share();
        let capacity = a.capacity();
        let unique_ptr = a.as_ptr();
        a.clear_reusing_capacity();
        assert!(matches!(a, Buffer::Owned(_)));
        assert!(a.capacity() >= capacity);
        assert_eq!(a.as_ptr(), unique_ptr);
        a.push(Counted(42));
        a.share();
        let b = a.clone();
        let before = CLONES.load(Ordering::SeqCst);
        let old_ptr = b.as_ptr();
        #[cfg(feature = "shared-buffer-observe")]
        let before_observations = observations();
        a.clear_reusing_capacity();
        assert!(matches!(a, Buffer::Owned(_)));
        assert!(a.is_empty());
        assert!(a.capacity() >= capacity);
        assert_ne!(a.as_ptr(), old_ptr);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].0, 42);
        assert_eq!(CLONES.load(Ordering::SeqCst), before);
        #[cfg(feature = "shared-buffer-observe")]
        {
            let after = observations();
            assert_eq!(after.aliased_clears - before_observations.aliased_clears, 1);
            assert_eq!(
                after.aliased_clear_capacity_bytes
                    - before_observations.aliased_clear_capacity_bytes,
                capacity * size_of::<Counted>()
            );
            std::eprintln!(
                "aliased clear: prior capacity={capacity}, requested bytes={}, resulting capacity={}",
                capacity * size_of::<Counted>(),
                a.capacity()
            );
        }
    }
    #[test]
    fn empty_buffer_stays_owned() {
        let mut a: Buffer<u32> = Buffer::default();
        a.share();
        assert!(matches!(a, Buffer::Owned(_)));
    }
}
