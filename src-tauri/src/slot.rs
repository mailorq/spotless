// SPDX-License-Identifier: GPL-3.0-or-later
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use spotless_core::Cancel;

const CANCEL_POLL: Duration = Duration::from_millis(100);

/// Ends when `cancel` is asked for, so that it can race an operation in `select!`.
pub async fn cancelled(cancel: &Cancel) {
    while !cancel.is_cancelled() {
        tokio::time::sleep(CANCEL_POLL).await;
    }
}

/// One long operation of a kind at a time, with the means to cancel it.
#[derive(Default)]
pub struct Slot(Arc<Mutex<Option<Cancel>>>);

/// The operation that runs. Dropping it, also when its thread panics, lets the next one start.
pub struct Running {
    pub cancel: Cancel,
    slot: Arc<Mutex<Option<Cancel>>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

impl Slot {
    /// Takes the slot until the returned value is dropped; `None` while it is taken.
    pub fn begin(&self) -> Option<Running> {
        let mut running = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if running.is_some() {
            return None;
        }
        let cancel = Cancel::new();
        *running = Some(cancel.clone());
        Some(Running {
            cancel,
            slot: Arc::clone(&self.0),
        })
    }

    /// Asks the operation that runs, if any, to stop.
    pub fn cancel(&self) {
        if let Some(cancel) = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            cancel.cancel();
        }
    }

    /// Cancels what runs and waits up to `timeout` for it to end. Returns whether it did.
    pub fn stop(&self, timeout: Duration) -> bool {
        self.cancel();
        let deadline = Instant::now() + timeout;
        while self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
        {
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopping_cancels_what_runs_and_waits_for_it() {
        let slot = Slot::default();
        assert!(slot.stop(Duration::ZERO));

        let running = slot.begin().unwrap();
        let worker = thread::spawn(move || {
            while !running.cancel.is_cancelled() {
                thread::sleep(Duration::from_millis(5));
            }
            thread::sleep(Duration::from_millis(50));
            drop(running);
        });
        assert!(slot.stop(Duration::from_secs(5)));
        worker.join().unwrap();
        assert!(slot.begin().is_some());
    }

    #[test]
    fn stopping_gives_up_on_an_operation_that_does_not_end() {
        let slot = Slot::default();
        let _held = slot.begin().unwrap();
        assert!(!slot.stop(Duration::from_millis(50)));
    }

    #[test]
    fn one_operation_runs_at_a_time_and_a_panic_ends_it() {
        let slot = Slot::default();
        let running = slot.begin().unwrap();
        assert!(slot.begin().is_none());
        drop(running);
        let running = slot.begin().unwrap();
        let panicked = thread::spawn(move || {
            let _running = running;
            panic!("the operation failed");
        })
        .join();
        assert!(panicked.is_err());
        assert!(slot.begin().is_some());
    }
}
