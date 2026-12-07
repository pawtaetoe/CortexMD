// The Admin tier's unlock gate (docs/04 §5, Unlock Gate): on Android and iOS, admin calls
// need a biometric or device-credential unlock in the last 5 minutes. Desktop has none.

use std::sync::{Arc, Mutex};

use crate::lock;

// How long one unlock lasts.
const UNLOCK_SECS: i64 = 5 * 60;

// Unix seconds now; a fixed clock in tests.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub struct UnlockGate {
    // Whether this platform has the gate at all.
    required: bool,
    clock: Clock,
    // Unix seconds the last unlock lasts until.
    until: Mutex<Option<i64>>,
}

impl UnlockGate {
    pub fn new(required: bool, clock: Clock) -> Self {
        Self {
            required,
            clock,
            until: Mutex::new(None),
        }
    }

    pub fn locked(&self) -> bool {
        self.required && lock(&self.until).is_none_or(|until| (self.clock)() >= until)
    }

    // Records an unlock that just succeeded; when it lapses.
    pub fn unlock(&self) -> i64 {
        let until = (self.clock)() + UNLOCK_SECS;
        *lock(&self.until) = Some(until);
        until
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::*;

    const START: i64 = 1_765_000_000;

    fn gate(required: bool) -> (UnlockGate, Arc<AtomicI64>) {
        let now = Arc::new(AtomicI64::new(START));
        let clock = Arc::clone(&now);
        let gate = UnlockGate::new(required, Arc::new(move || clock.load(Ordering::SeqCst)));
        (gate, now)
    }

    #[test]
    fn a_phone_is_locked_until_unlocked() {
        let (gate, _) = gate(true);
        assert!(gate.locked());
        assert_eq!(gate.unlock(), START + 300);
        assert!(!gate.locked());
    }

    #[test]
    fn an_unlock_lasts_five_minutes_to_the_second() {
        let (gate, now) = gate(true);
        gate.unlock();
        now.store(START + 299, Ordering::SeqCst);
        assert!(!gate.locked());
        now.store(START + 300, Ordering::SeqCst);
        assert!(gate.locked());
    }

    #[test]
    fn desktop_is_never_locked() {
        let (gate, now) = gate(false);
        assert!(!gate.locked());
        now.store(START + 10_000, Ordering::SeqCst);
        assert!(!gate.locked());
    }
}
