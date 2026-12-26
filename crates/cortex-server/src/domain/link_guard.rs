// Rate limits and lockouts on the public listener (docs/05 §2, Rate Limits), kept in this
// process's memory and read against an injected clock:
// - Requests: 300 a minute per IP and 600 per link; files and live updates of a link the IP
//   has opened don't count.
// - Code guessing: 10 failed lookups a minute per IP, then a lockout of 10 minutes doubling
//   on each repeat up to 24 hours, which never blocks a link the IP opened before it began.
//   Past 1,000 failed lookups an hour server-wide, each IP gets one lookup in flight and every
//   failed answer waits in one queue released at one a second; a full queue locks the IP out.
// - Passwords: per (link, IP) each try after 5 wrong waits twice as long as the last (1 s up
//   to 15 min); 20 wrong an hour from one IP lock it out for an hour; 100 wrong an hour on one
//   link leave it one try a minute, from anyone. A right one resets its (link, IP) count.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::domain::client_ip::IpKey;
use crate::domain::presence::Clock;
use crate::domain::rate_limit::RateLimiter;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const IP_REQUESTS: u32 = 300;
const LINK_REQUESTS: u32 = 600;
const FAILED_LOOKUPS: u32 = 10;
const FIRST_LOCKOUT: Duration = Duration::from_secs(10 * 60);
const LONGEST_LOCKOUT: Duration = Duration::from_secs(24 * 60 * 60);
const SERVER_FAILED_LOOKUPS: u32 = 1000;
const FAILURE_RELEASE: Duration = Duration::from_secs(1);
// Failed answers the shared queue holds while under attack.
const FAILURE_QUEUE: u32 = 60;
const FREE_PASSWORD_TRIES: u32 = 5;
const FIRST_PASSWORD_DELAY: Duration = Duration::from_secs(1);
const LONGEST_PASSWORD_DELAY: Duration = Duration::from_secs(15 * 60);
const IP_PASSWORD_FAILURES: u32 = 20;
const LINK_PASSWORD_FAILURES: u32 = 100;
const SLOW_LINK_TRY: Duration = MINUTE;
// Entries kept before stale ones are dropped, so a flood of keys stays bounded.
const PRUNE_AT: usize = 10_000;

// What becomes of a failed lookup's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failed {
    // Answer `NOT_FOUND` now.
    Answer,
    // Answer `NOT_FOUND` after this long.
    Wait(Duration),
    // Answer `429`, retrying after this long.
    Refused(Duration),
}

#[derive(Clone, Copy)]
struct Lockout {
    since: Instant,
    until: Instant,
    // The next lockout's length, doubled on each one.
    next: Duration,
}

#[derive(Clone, Copy)]
struct Counter {
    started: Instant,
    count: u32,
}

impl Counter {
    // Counts one more in a window of `window`, starting a new window once it has passed.
    fn bump(slot: &mut Option<Counter>, now: Instant, window: Duration) -> u32 {
        let counter = slot.get_or_insert(Counter {
            started: now,
            count: 0,
        });
        if now.duration_since(counter.started) >= window {
            *counter = Counter {
                started: now,
                count: 0,
            };
        }
        counter.count += 1;
        counter.count
    }

    fn current(slot: Option<Counter>, now: Instant, window: Duration) -> u32 {
        slot.filter(|counter| now.duration_since(counter.started) < window)
            .map_or(0, |counter| counter.count)
    }
}

#[derive(Clone, Copy)]
struct PasswordPair {
    fails: u32,
    next_try: Instant,
}

#[derive(Default)]
struct State {
    lockouts: HashMap<IpKey, Lockout>,
    // When each IP first opened each link.
    opened: HashMap<(IpKey, String), Instant>,
    server_failures: Option<Counter>,
    queue_free_at: Option<Instant>,
    // When each queued failed answer is due, whether or not its client still waits.
    in_flight: HashMap<IpKey, Instant>,
    password_pairs: HashMap<(String, IpKey), PasswordPair>,
    password_ips: HashMap<IpKey, Option<Counter>>,
    password_locks: HashMap<IpKey, Instant>,
    password_links: HashMap<String, (Option<Counter>, Option<Instant>)>,
}

pub struct LinkGuard {
    clock: Arc<dyn Clock>,
    ip_requests: RateLimiter<IpKey>,
    link_requests: RateLimiter<String>,
    failed_lookups: RateLimiter<IpKey>,
    state: Mutex<State>,
}

impl LinkGuard {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            ip_requests: RateLimiter::new(IP_REQUESTS, MINUTE),
            link_requests: RateLimiter::new(LINK_REQUESTS, MINUTE),
            failed_lookups: RateLimiter::new(FAILED_LOOKUPS, MINUTE),
            state: Mutex::new(State::default()),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // Counts a request on `link_id` from `ip`; past a limit, how long until it may retry.
    pub fn request(&self, ip: IpKey, link_id: &str) -> Result<(), Duration> {
        let now = self.clock.now();
        self.ip_requests.check(ip, now)?;
        self.link_requests.check(link_id.to_owned(), now)
    }

    // Whether `ip` has opened `link_id`, so its files and live updates go uncounted.
    pub fn has_opened(&self, ip: IpKey, link_id: &str) -> bool {
        self.state().opened.contains_key(&(ip, link_id.to_owned()))
    }

    // A lookup of `ip` found live link `link_id`: refused only while `ip` is locked out and
    // hadn't opened the link before the lockout began.
    pub fn found(&self, ip: IpKey, link_id: &str) -> Result<(), Duration> {
        let now = self.clock.now();
        let mut state = self.state();
        let key = (ip, link_id.to_owned());
        let opened = state.opened.get(&key).copied();
        if let Some(lockout) = state.lockouts.get(&ip).copied()
            && lockout.until > now
            && opened.is_none_or(|at| at > lockout.since)
        {
            return Err(lockout.until - now);
        }
        if opened.is_none() {
            if state.opened.len() >= PRUNE_AT {
                state
                    .opened
                    .retain(|_, at| now.duration_since(*at) < LONGEST_LOCKOUT);
            }
            state.opened.insert(key, now);
        }
        Ok(())
    }

    // A lookup of `ip` that found no live link.
    pub fn failed(&self, ip: IpKey) -> Failed {
        let now = self.clock.now();
        let mut state = self.state();
        if let Some(wait) = locked(&state, ip, now) {
            return Failed::Refused(wait);
        }
        let server = Counter::bump(&mut state.server_failures, now, HOUR);
        if self.failed_lookups.check(ip, now).is_err() {
            return Failed::Refused(lock_out(&mut state, ip, now));
        }
        if server <= SERVER_FAILED_LOOKUPS {
            return Failed::Answer;
        }
        state.in_flight.retain(|_, due| *due > now);
        if state.in_flight.contains_key(&ip) {
            return Failed::Refused(FAILURE_RELEASE);
        }
        let slot = state.queue_free_at.filter(|at| *at > now).unwrap_or(now);
        let wait = slot - now;
        if wait >= FAILURE_RELEASE * FAILURE_QUEUE {
            return Failed::Refused(lock_out(&mut state, ip, now));
        }
        state.in_flight.insert(ip, slot);
        state.queue_free_at = Some(slot + FAILURE_RELEASE);
        Failed::Wait(wait)
    }

    // Whether `ip` may try a password on `link_id` now; if not, how long until it may.
    pub fn may_try_password(&self, ip: IpKey, link_id: &str) -> Result<(), Duration> {
        let now = self.clock.now();
        let mut state = self.state();
        if let Some(until) = state.password_locks.get(&ip).copied()
            && until > now
        {
            return Err(until - now);
        }
        if let Some(pair) = state.password_pairs.get(&(link_id.to_owned(), ip))
            && pair.next_try > now
        {
            return Err(pair.next_try - now);
        }
        if let Some((counter, last)) = state.password_links.get_mut(link_id)
            && Counter::current(*counter, now, HOUR) >= LINK_PASSWORD_FAILURES
        {
            if let Some(last) = *last
                && now.duration_since(last) < SLOW_LINK_TRY
            {
                return Err(SLOW_LINK_TRY - now.duration_since(last));
            }
            *last = Some(now);
        }
        Ok(())
    }

    // A wrong password from `ip` on `link_id`.
    pub fn wrong_password(&self, ip: IpKey, link_id: &str) {
        let now = self.clock.now();
        let mut state = self.state();
        if state.password_pairs.len() >= PRUNE_AT {
            state
                .password_pairs
                .retain(|_, pair| now.duration_since(pair.next_try) < HOUR);
        }
        let pair = state
            .password_pairs
            .entry((link_id.to_owned(), ip))
            .or_insert(PasswordPair {
                fails: 0,
                next_try: now,
            });
        pair.fails += 1;
        if pair.fails >= FREE_PASSWORD_TRIES {
            let doublings = (pair.fails - FREE_PASSWORD_TRIES).min(20);
            let delay = FIRST_PASSWORD_DELAY
                .saturating_mul(1 << doublings)
                .min(LONGEST_PASSWORD_DELAY);
            pair.next_try = now + delay;
        }
        let by_ip = Counter::bump(state.password_ips.entry(ip).or_default(), now, HOUR);
        if by_ip >= IP_PASSWORD_FAILURES {
            state.password_locks.insert(ip, now + HOUR);
        }
        let (by_link, _) = state.password_links.entry(link_id.to_owned()).or_default();
        Counter::bump(by_link, now, HOUR);
    }

    // A right password from `ip` on `link_id` resets that pair's count.
    pub fn right_password(&self, ip: IpKey, link_id: &str) {
        self.state()
            .password_pairs
            .remove(&(link_id.to_owned(), ip));
    }
}

// How long `ip` stays locked out, if it is.
fn locked(state: &State, ip: IpKey, now: Instant) -> Option<Duration> {
    let lockout = state.lockouts.get(&ip)?;
    (lockout.until > now).then(|| lockout.until - now)
}

// Locks `ip` out for its next lockout's length, doubling the one after; how long.
fn lock_out(state: &mut State, ip: IpKey, now: Instant) -> Duration {
    let length = state
        .lockouts
        .get(&ip)
        .map_or(FIRST_LOCKOUT, |lockout| lockout.next);
    if state.lockouts.len() >= PRUNE_AT {
        state
            .lockouts
            .retain(|_, lockout| now.duration_since(lockout.until) < LONGEST_LOCKOUT);
    }
    state.lockouts.insert(
        ip,
        Lockout {
            since: now,
            until: now + length,
            next: (length * 2).min(LONGEST_LOCKOUT),
        },
    );
    length
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestClock(Mutex<Instant>);

    impl Clock for TestClock {
        fn now(&self) -> Instant {
            *self.0.lock().unwrap()
        }
    }

    fn guard() -> (Arc<TestClock>, LinkGuard) {
        let clock = Arc::new(TestClock(Mutex::new(Instant::now())));
        let guard = LinkGuard::new(Arc::clone(&clock) as Arc<dyn Clock>);
        (clock, guard)
    }

    fn advance(clock: &TestClock, by: Duration) {
        *clock.0.lock().unwrap() += by;
    }

    fn ip(address: &str) -> IpKey {
        IpKey::of(address.parse().unwrap())
    }

    #[test]
    fn requests_are_limited_per_ip_and_per_link() {
        let (clock, guard) = guard();
        for _ in 0..IP_REQUESTS {
            guard.request(ip("198.51.100.7"), "l1").unwrap();
        }
        assert!(guard.request(ip("198.51.100.7"), "l2").is_err());
        // The same /64 is one IP.
        let v6 = |n: u32| ip(&format!("2001:db8:1:2::{n:x}"));
        for n in 0..IP_REQUESTS {
            guard.request(v6(n), "l3").unwrap();
        }
        assert!(guard.request(v6(9999), "l3").is_err());
        for n in 0..(LINK_REQUESTS - IP_REQUESTS) {
            guard
                .request(ip(&format!("203.0.113.{}", n % 250)), "l3")
                .ok();
        }
        assert!(guard.request(ip("192.0.2.1"), "l3").is_err());
        advance(&clock, MINUTE);
        assert!(guard.request(ip("198.51.100.7"), "l1").is_ok());
    }

    #[test]
    fn failed_lookups_lock_an_ip_out_for_doubling_lengths() {
        let (clock, guard) = guard();
        let guesser = ip("198.51.100.7");
        for _ in 0..FAILED_LOOKUPS {
            assert_eq!(guard.failed(guesser), Failed::Answer);
        }
        assert_eq!(guard.failed(guesser), Failed::Refused(FIRST_LOCKOUT));
        assert_eq!(guard.failed(guesser), Failed::Refused(FIRST_LOCKOUT));
        // Another IP isn't touched.
        assert_eq!(guard.failed(ip("198.51.100.8")), Failed::Answer);
        advance(&clock, FIRST_LOCKOUT);
        for _ in 0..FAILED_LOOKUPS {
            assert_eq!(guard.failed(guesser), Failed::Answer);
        }
        assert_eq!(guard.failed(guesser), Failed::Refused(FIRST_LOCKOUT * 2));
    }

    #[test]
    fn a_lockout_never_blocks_a_link_opened_before_it() {
        let (_clock, guard) = guard();
        let office = ip("198.51.100.7");
        guard.found(office, "kept").unwrap();
        for _ in 0..=FAILED_LOOKUPS {
            guard.failed(office);
        }
        assert!(guard.found(office, "kept").is_ok());
        assert!(guard.found(office, "new").is_err());
    }

    #[test]
    fn under_attack_failed_answers_wait_in_one_queue() {
        let (clock, guard) = guard();
        for n in 0..SERVER_FAILED_LOOKUPS {
            let attacker = ip(&format!("10.{}.{}.1", n / 250, n % 250));
            assert_eq!(guard.failed(attacker), Failed::Answer);
        }
        let first = ip("198.51.100.1");
        let second = ip("198.51.100.2");
        assert_eq!(guard.failed(first), Failed::Wait(Duration::ZERO));
        assert_eq!(guard.failed(second), Failed::Wait(FAILURE_RELEASE));
        // One lookup in flight per IP, until its answer is due.
        assert_eq!(guard.failed(second), Failed::Refused(FAILURE_RELEASE));
        advance(&clock, FAILURE_RELEASE);
        assert_eq!(guard.failed(second), Failed::Wait(FAILURE_RELEASE));
    }

    #[test]
    fn wrong_passwords_slow_a_pair_then_lock_the_ip() {
        let (clock, guard) = guard();
        let holder = ip("198.51.100.7");
        for _ in 0..FREE_PASSWORD_TRIES - 1 {
            guard.may_try_password(holder, "l1").unwrap();
            guard.wrong_password(holder, "l1");
        }
        guard.may_try_password(holder, "l1").unwrap();
        guard.wrong_password(holder, "l1");
        assert_eq!(
            guard.may_try_password(holder, "l1"),
            Err(FIRST_PASSWORD_DELAY)
        );
        advance(&clock, FIRST_PASSWORD_DELAY);
        guard.wrong_password(holder, "l1");
        assert_eq!(
            guard.may_try_password(holder, "l1"),
            Err(FIRST_PASSWORD_DELAY * 2)
        );
        // Another link from the same IP isn't slowed, until the IP's hourly count runs out.
        assert!(guard.may_try_password(holder, "l2").is_ok());
        for _ in 0..IP_PASSWORD_FAILURES {
            guard.wrong_password(holder, "l2");
        }
        assert_eq!(guard.may_try_password(holder, "l3"), Err(HOUR));
        // A right password resets the pair.
        advance(&clock, HOUR);
        guard.right_password(holder, "l1");
        assert!(guard.may_try_password(holder, "l1").is_ok());
    }

    #[test]
    fn a_link_with_many_wrong_passwords_takes_one_try_a_minute() {
        let (clock, guard) = guard();
        for n in 0..LINK_PASSWORD_FAILURES {
            guard.wrong_password(ip(&format!("10.0.{}.{}", n / 250, n % 250)), "l1");
        }
        let someone = ip("198.51.100.7");
        assert!(guard.may_try_password(someone, "l1").is_ok());
        assert_eq!(
            guard.may_try_password(ip("198.51.100.8"), "l1"),
            Err(SLOW_LINK_TRY)
        );
        advance(&clock, SLOW_LINK_TRY);
        assert!(guard.may_try_password(someone, "l1").is_ok());
    }
}
