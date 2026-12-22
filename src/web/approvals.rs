use std::time::{Duration, SystemTime};

use super::{
    error::{EXPIRED, LOCAL, STALE, USED},
    runner::boot,
    *,
};

pub(super) const LIFETIME: Duration = Duration::from_secs(300);
const KEPT: usize = 64;

#[cfg(test)]
pub(super) static SKIPPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The clock for what lives only in memory. It counts sleep, and the browser fixture can move it.
pub(super) fn uptime() -> Duration {
    #[cfg(test)]
    return boot() + Duration::from_secs(SKIPPED.load(std::sync::atomic::Ordering::SeqCst));
    #[cfg(not(test))]
    boot()
}

pub(super) fn random() -> ApiResult<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| LOCAL)?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

enum Scope<T> {
    Open(T),
    Used,
    Replaced,
}

struct Offer<T> {
    key: String,
    nonce: String,
    created: SystemTime,
    started: Duration,
    scope: Scope<T>,
}

impl<T> Offer<T> {
    fn current(&self) -> bool {
        uptime().saturating_sub(self.started) < LIFETIME
            && self.created.elapsed().is_ok_and(|age| age < LIFETIME)
    }
}

pub(super) struct Approvals<T>(Mutex<Vec<Offer<T>>>);

impl<T> Default for Approvals<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Approvals<T> {
    pub(super) fn new() -> Self {
        Self(Mutex::default())
    }

    pub(super) fn issue(&self, key: String, scope: T) -> ApiResult<String> {
        let nonce = random()?;
        let mut offers = lock(&self.0);
        for offer in offers.iter_mut() {
            if matches!(offer.scope, Scope::Open(_)) && (offer.key == key || !offer.current()) {
                offer.scope = Scope::Replaced;
            }
        }
        if offers.len() == KEPT {
            offers.remove(0);
        }
        offers.push(Offer {
            key,
            nonce: nonce.clone(),
            scope: Scope::Open(scope),
            created: SystemTime::now(),
            started: uptime(),
        });
        Ok(nonce)
    }

    pub(super) fn take(&self, nonce: &str) -> ApiResult<T> {
        let mut offers = lock(&self.0);
        let offer = offers.iter_mut().find(|o| o.nonce == nonce).ok_or(STALE)?;
        let expired = !offer.current();
        match std::mem::replace(&mut offer.scope, Scope::Used) {
            Scope::Open(_) if expired => Err(EXPIRED),
            Scope::Open(scope) => Ok(scope),
            Scope::Used => Err(USED),
            Scope::Replaced => {
                offer.scope = Scope::Replaced;
                Err(if expired { EXPIRED } else { STALE })
            }
        }
    }
}

#[test]
fn an_approval_works_once_and_says_why_it_ended() {
    let offers = Approvals::new();
    let age = |i: usize| offers.0.lock().unwrap()[i].created -= LIFETIME;
    let first = offers.issue("example/tide".into(), 1).unwrap();
    let second = offers.issue("example/snow".into(), 2).unwrap();
    age(0);
    assert_eq!(offers.take(&first), Err(EXPIRED));
    assert_eq!(offers.take(&second), Ok(2));
    assert_eq!(offers.take(&second), Err(USED));
    let replaced = offers.issue("example/tide".into(), 3).unwrap();
    let current = offers.issue("example/tide".into(), 4).unwrap();
    assert_eq!(offers.take(&replaced), Err(STALE));
    age(3);
    offers.issue("example/snow".into(), 5).unwrap();
    assert_eq!(offers.take(&current), Err(EXPIRED));
    assert_eq!(offers.take("unknown"), Err(STALE));
}
