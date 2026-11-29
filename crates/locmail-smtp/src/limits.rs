//! Connection limits and authentication rate limiting.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

/// Failures an address may accumulate before it is throttled.
const AUTH_BURST: u32 = 20;
/// One failure is forgiven per interval.
const AUTH_REFILL: Duration = Duration::from_secs(3);
const MAX_TRACKED_ADDRESSES: usize = 4_096;

/// A poisoned lock only means a panic elsewhere; the counters remain usable.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, Clone)]
pub(crate) struct ConnectionRegistry {
    state: Arc<Mutex<Connections>>,
    maximum: usize,
    maximum_per_address: usize,
}

#[derive(Debug, Default)]
struct Connections {
    total: usize,
    per_address: HashMap<IpAddr, usize>,
}

/// Releases the connection slot when dropped.
#[derive(Debug)]
pub(crate) struct ConnectionPermit {
    state: Arc<Mutex<Connections>>,
    address: IpAddr,
}

impl ConnectionRegistry {
    pub(crate) fn new(maximum: usize, maximum_per_address: usize) -> Self {
        Self {
            state: Arc::default(),
            maximum,
            maximum_per_address,
        }
    }

    pub(crate) fn try_register(&self, address: IpAddr) -> Option<ConnectionPermit> {
        let mut state = lock(&self.state);
        if state.total >= self.maximum {
            return None;
        }
        let current = state.per_address.get(&address).copied().unwrap_or(0);
        if current >= self.maximum_per_address {
            return None;
        }
        state.per_address.insert(address, current + 1);
        state.total += 1;
        Some(ConnectionPermit {
            state: Arc::clone(&self.state),
            address,
        })
    }
}

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        let mut state = lock(&self.state);
        state.total = state.total.saturating_sub(1);
        match state.per_address.get_mut(&self.address) {
            Some(count) if *count > 1 => *count -= 1,
            _ => {
                state.per_address.remove(&self.address);
            }
        }
    }
}

/// A leaky bucket of failed logins per address. Successful logins cost
/// nothing, so a correctly configured application is never throttled by its own
/// traffic.
#[derive(Debug, Default)]
pub(crate) struct AuthLimiter(Mutex<HashMap<IpAddr, Bucket>>);

#[derive(Debug, Clone, Copy)]
struct Bucket {
    failures: u32,
    updated: Instant,
}

impl Bucket {
    fn drain(&mut self, now: Instant) {
        let intervals =
            now.saturating_duration_since(self.updated).as_millis() / AUTH_REFILL.as_millis();
        let forgiven = u32::try_from(intervals).unwrap_or(u32::MAX);
        if forgiven > 0 {
            self.failures = self.failures.saturating_sub(forgiven);
            self.updated += AUTH_REFILL * forgiven.min(AUTH_BURST);
            if self.failures == 0 {
                self.updated = now;
            }
        }
    }
}

impl AuthLimiter {
    pub(crate) fn is_allowed(&self, address: IpAddr, now: Instant) -> bool {
        let mut buckets = lock(&self.0);
        buckets.get_mut(&address).is_none_or(|bucket| {
            bucket.drain(now);
            bucket.failures < AUTH_BURST
        })
    }

    pub(crate) fn record_failure(&self, address: IpAddr, now: Instant) {
        let mut buckets = lock(&self.0);
        if buckets.len() >= MAX_TRACKED_ADDRESSES {
            buckets.retain(|_, bucket| {
                bucket.drain(now);
                bucket.failures > 0
            });
        }
        let bucket = buckets.entry(address).or_insert(Bucket {
            failures: 0,
            updated: now,
        });
        bucket.drain(now);
        bucket.failures = (bucket.failures + 1).min(AUTH_BURST);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADDRESS: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);

    #[test]
    fn connection_limits_are_enforced_and_released() {
        let registry = ConnectionRegistry::new(3, 2);
        let other: IpAddr = "10.0.0.1".parse().unwrap();
        let first = registry.try_register(ADDRESS).unwrap();
        let _second = registry.try_register(ADDRESS).unwrap();
        assert!(registry.try_register(ADDRESS).is_none(), "per address");
        let _third = registry.try_register(other).unwrap();
        assert!(registry.try_register(other).is_none(), "total");
        drop(first);
        assert!(registry.try_register(other).is_some());
    }

    #[test]
    fn repeated_failures_are_throttled_and_forgiven() {
        let limiter = AuthLimiter::default();
        let start = Instant::now();
        for _ in 0..AUTH_BURST {
            assert!(limiter.is_allowed(ADDRESS, start));
            limiter.record_failure(ADDRESS, start);
        }
        assert!(!limiter.is_allowed(ADDRESS, start));
        assert!(limiter.is_allowed(ADDRESS, start + AUTH_REFILL));
        limiter.record_failure(ADDRESS, start + AUTH_REFILL);
        assert!(!limiter.is_allowed(ADDRESS, start + AUTH_REFILL));
        assert!(limiter.is_allowed(ADDRESS, start + AUTH_REFILL * AUTH_BURST * 2));
    }
}
