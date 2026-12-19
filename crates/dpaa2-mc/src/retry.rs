//! The one bounded retry loop both backends ride (portal-evidence-hardening D1).
//!
//! A [`RetryPolicy`] runs an operation until it stops being retryable or the shared
//! bound runs out, and reports how many attempts it made, so a give-up can say so
//! honestly. Retry is adapter policy: it lives here, never in the policy-free hal
//! (ADR-0018).

use std::time::Duration;

/// How many times a busy portal is tried before giving up with
/// [`Error::PortalBusy`](dpaa2_api::core::error::Error::PortalBusy). The identical
/// command, since nothing reached the MC (ADR-0006). Both backends share this bound and
/// [`PORTAL_OPEN_BACKOFF`] (mc-portal-backend design D9).
pub(crate) const PORTAL_OPEN_ATTEMPTS: u32 = 5;

/// The pause between attempts. Short on purpose: the concurrent opener is a restool
/// command that releases the portal in well under this window, and the exhaustion path
/// stays sub-second. ponytail: fixed backoff; a named knob to raise if a board needs it.
pub(crate) const PORTAL_OPEN_BACKOFF: Duration = Duration::from_millis(20);

/// Runs an operation within the shared bound (portal-evidence-hardening D1). The loop
/// lives in [`Self::run_within`] alone; an implementation chooses only how it pauses.
pub(crate) trait RetryPolicy {
    /// Waits `backoff` between two attempts.
    fn pause(&self, backoff: Duration);

    /// Runs `op` until `retryable` rejects its outcome or [`PORTAL_OPEN_ATTEMPTS`]
    /// attempts ran, returning the last outcome and the attempts made.
    fn run<T>(&self, op: impl FnMut() -> T, retryable: impl Fn(&T) -> bool) -> (T, u32) {
        self.run_within(PORTAL_OPEN_ATTEMPTS, PORTAL_OPEN_BACKOFF, op, retryable)
    }

    /// Runs `op` until `retryable` rejects its outcome or `bound` attempts ran, pausing
    /// `backoff` between two, and returns the last outcome and the attempts made.
    fn run_within<T>(
        &self,
        bound: u32,
        backoff: Duration,
        mut op: impl FnMut() -> T,
        retryable: impl Fn(&T) -> bool,
    ) -> (T, u32) {
        let mut attempts = 1;
        loop {
            let outcome = op();
            if attempts >= bound || !retryable(&outcome) {
                return (outcome, attempts);
            }
            self.pause(backoff);
            attempts += 1;
        }
    }
}

/// The production pace: the caller's backoff between attempts, fixed; [`PORTAL_OPEN_BACKOFF`]
/// for the portal, as restool's shim paces them (mc-portal-backend design D9).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SharedBounds;

impl RetryPolicy for SharedBounds {
    fn pause(&self, backoff: Duration) {
        std::thread::sleep(backoff);
    }
}

/// The same bound without the pause, for tests (portal-evidence-hardening D2).
#[cfg(test)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct NoSleep;

#[cfg(test)]
impl RetryPolicy for NoSleep {
    fn pause(&self, _: Duration) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs an operation that fails `fails` times, under `NoSleep`.
    fn run(fails: u32) -> (Result<(), ()>, u32) {
        let mut calls = 0;
        NoSleep.run(
            || {
                calls += 1;
                if calls > fails { Ok(()) } else { Err(()) }
            },
            Result::is_err,
        )
    }

    #[test]
    fn a_clearing_failure_reports_the_attempts_that_ran() {
        assert_eq!(run(0), (Ok(()), 1));
        assert_eq!(run(3), (Ok(()), 4));
    }

    #[test]
    fn a_failure_that_never_clears_stops_at_the_shared_bound() {
        assert_eq!(run(u32::MAX), (Err(()), PORTAL_OPEN_ATTEMPTS));
    }

    #[test]
    fn a_non_retryable_outcome_returns_at_once() {
        let mut calls = 0;
        let outcome = NoSleep.run(
            || {
                calls += 1;
                Err::<(), _>(calls)
            },
            |_| false,
        );
        assert_eq!(outcome, (Err(1), 1));
    }

    #[test]
    fn the_shared_bounds_pause_between_attempts() {
        let started = std::time::Instant::now();
        let ((), attempts) = SharedBounds.run(|| (), |()| true);
        assert_eq!(attempts, PORTAL_OPEN_ATTEMPTS);
        assert!(started.elapsed() >= PORTAL_OPEN_BACKOFF * (PORTAL_OPEN_ATTEMPTS - 1));
    }
}
