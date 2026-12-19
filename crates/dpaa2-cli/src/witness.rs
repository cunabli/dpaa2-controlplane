//! The board witness build's hold before child population: an ordering point for the rollback
//! witness, compiled only with the `board-witness` feature (R23; ADR-0024).

use std::time::Duration;

use crate::error::mapping::WITNESS_HOLD_INVALID;
use crate::error::report::{Failure, Reason};

/// The hold the variable's `value` asks for: none when unset or empty, else whole seconds in
/// 1..=30; any other value is refused, never ignored.
pub(crate) fn hold(value: Option<&str>) -> Result<Option<Duration>, Failure> {
    let seconds = match value {
        None | Some("") => return Ok(None),
        Some(value) => value.parse::<u64>(),
    };
    if let Ok(seconds @ 1..=30) = seconds {
        return Ok(Some(Duration::from_secs(seconds)));
    }
    let summary = &WITNESS_HOLD_INVALID.entry().summary;
    Err(Failure::refused(
        Reason::new(WITNESS_HOLD_INVALID, summary).into(),
    ))
}

/// Sleeps for `hold` between two warnings on the invocation's stderr, so a run never holds
/// silently.
pub(crate) fn pause(hold: Duration) {
    let seconds = hold.as_secs();
    tracing::warn!("TEST HOLD: pausing {seconds}s before child population");
    std::thread::sleep(hold);
    tracing::warn!("TEST HOLD: resumed after {seconds}s; populating the children");
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    #[test]
    fn the_hold_is_strict() {
        assert_eq!(super::hold(None).ok(), Some(None));
        assert_eq!(super::hold(Some("")).ok(), Some(None));
        assert_eq!(
            super::hold(Some("3")).ok(),
            Some(Some(Duration::from_secs(3)))
        );
        for bad in ["0", "31", "junk", "-1", " 3", "\u{fffd}"] {
            assert!(super::hold(Some(bad)).is_err(), "{bad}");
        }
    }
}
