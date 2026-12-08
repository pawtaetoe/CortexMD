// A fixed-window limit per key (a client IP, or an email address), kept in this process's
// memory: the server is one process, and a restart only resets the windows.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::domain::client_ip::IpKey;

// Windows kept before expired ones are dropped, so a flood of keys stays bounded.
const PRUNE_AT: usize = 10_000;

pub struct RateLimiter<K = IpKey> {
    max: u32,
    window: Duration,
    windows: Mutex<HashMap<K, Window>>,
}

#[derive(Clone, Copy)]
struct Window {
    started: Instant,
    count: u32,
}

impl<K: Eq + Hash> RateLimiter<K> {
    pub fn new(max: u32, window: Duration) -> Self {
        Self {
            max,
            window,
            windows: Mutex::new(HashMap::new()),
        }
    }

    // Counts one attempt by `key` at `now`; past the limit, how long until its window ends.
    pub fn check(&self, key: K, now: Instant) -> Result<(), Duration> {
        let mut windows = self.windows.lock().unwrap_or_else(PoisonError::into_inner);
        if windows.len() >= PRUNE_AT {
            windows.retain(|_, window| now.duration_since(window.started) < self.window);
        }
        let window = windows.entry(key).or_insert(Window {
            started: now,
            count: 0,
        });
        if now.duration_since(window.started) >= self.window {
            *window = Window {
                started: now,
                count: 0,
            };
        }
        if window.count >= self.max {
            return Err(self.window - now.duration_since(window.started));
        }
        window.count += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(ip: &str) -> IpKey {
        IpKey::of(ip.parse().unwrap())
    }

    #[test]
    fn the_limit_allows_max_attempts_per_window_then_refuses() {
        let limiter = RateLimiter::new(3, Duration::from_secs(60));
        let start = Instant::now();
        for _ in 0..3 {
            assert!(limiter.check(key("198.51.100.7"), start).is_ok());
        }
        let later = start + Duration::from_secs(20);
        assert_eq!(
            limiter.check(key("198.51.100.7"), later),
            Err(Duration::from_secs(40)),
        );
    }

    #[test]
    fn keys_count_separately_and_windows_reset() {
        let limiter = RateLimiter::new(1, Duration::from_secs(60));
        let start = Instant::now();
        assert!(limiter.check(key("198.51.100.7"), start).is_ok());
        assert!(limiter.check(key("198.51.100.8"), start).is_ok());
        assert!(limiter.check(key("198.51.100.7"), start).is_err());
        let just_before = start + Duration::from_secs(59);
        assert!(limiter.check(key("198.51.100.7"), just_before).is_err());
        let next_window = start + Duration::from_secs(60);
        assert!(limiter.check(key("198.51.100.7"), next_window).is_ok());
    }
}
