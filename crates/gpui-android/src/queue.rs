use super::input::Sample;
use concurrent_queue::ConcurrentQueue;
use std::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{AcqRel, Acquire, Relaxed, Release},
};

pub const CAPACITY: usize = 64;

/// One Android UI producer and one window consumer. Reset is out of band:
/// even a full queue cannot lose a CANCEL or make a stale UP commit a tap.
pub struct Queue {
    fifo: ConcurrentQueue<(u64, Sample)>,
    pending: AtomicBool,
    epoch: AtomicU64,
    overflow: AtomicU64,
    acknowledged: AtomicU64,
}

impl Queue {
    pub fn new() -> Self {
        Self {
            fifo: ConcurrentQueue::bounded(CAPACITY),
            pending: AtomicBool::new(false),
            epoch: AtomicU64::new(0),
            overflow: AtomicU64::new(0),
            acknowledged: AtomicU64::new(0),
        }
    }

    pub fn reset(&self) {
        self.epoch.fetch_add(1, AcqRel);
    }

    pub fn overflows(&self) -> u64 {
        self.overflow.load(Relaxed)
    }

    pub fn push(&self, sample: Sample) -> bool {
        let epoch = self.epoch.load(Acquire);
        if !sample.valid() {
            self.reset();
            return false;
        }
        if self.fifo.push((epoch, sample)).is_err() {
            self.overflow.fetch_add(1, Relaxed);
            self.reset();
            return false;
        }
        true
    }

    pub fn request_wake(&self) -> bool {
        !self.pending.swap(true, AcqRel)
    }

    pub fn drain(&self, mut dispatch: impl FnMut(Option<&Sample>)) {
        for _ in 0..CAPACITY {
            let next = self.fifo.pop().ok();
            let epoch = self.epoch.load(Acquire);
            if self.acknowledged.load(Relaxed) != epoch {
                dispatch(None);
                self.acknowledged.store(epoch, Release);
            }
            let Some((tag, sample)) = next else { break };
            if tag == epoch {
                dispatch(Some(&sample));
            }
        }
    }

    // Before this swap the producer may have skipped the wake. After it
    // the producer must wake us itself. Recheck both data and cancellation.
    pub fn rearm(&self) -> bool {
        self.pending.swap(false, AcqRel);
        !self.fifo.is_empty() || self.epoch.load(Acquire) != self.acknowledged.load(Relaxed)
    }
}
