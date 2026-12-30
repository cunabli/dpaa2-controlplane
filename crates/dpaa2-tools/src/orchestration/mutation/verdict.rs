//! The mutation's verdict and the pure judgment that renders it, the Rust image of `judge` in
//! `models/orchestration/mutation.qnt` (object-mutations design D5).
//!
//! The two reads are compared as typed values. The firmware's answer never decides alone: an
//! accepted act is judged by the read after it, and a failed act by whether the reads differ
//! (ADR-0003; ADR-0009).

use dpaa2_api::contract::ActError;

/// One read of the object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading<R> {
    /// The object is not listed.
    Missing,
    /// The object as it stands.
    Held(R),
}

/// What a verb expects of presence in the read after its acts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expectation {
    /// A create: the new object is listed.
    ShowsHeld,
    /// A destroy: the object is no longer listed.
    ShowsMissing,
    /// Every other verb: presence decides nothing.
    ShowsEither,
}

impl Expectation {
    fn contradicted_by<R>(self, after: &Reading<R>) -> bool {
        match self {
            Self::ShowsHeld => matches!(after, Reading::Missing),
            Self::ShowsMissing => matches!(after, Reading::Held(_)),
            Self::ShowsEither => false,
        }
    }
}

/// The mutation's answer; the frontend maps each case to its exit code.
#[derive(Debug)]
pub enum Verdict<R, E> {
    /// Every act was accepted, and the read after does not contradict the verb.
    Done {
        /// The read after the acts.
        after: Reading<R>,
    },
    /// Every act was accepted, but a destroy still lists the object or a create does not list
    /// the new one.
    Contradicted {
        /// The read after the acts.
        after: Reading<R>,
    },
    /// The read before found no such object; no act was sent.
    Absent,
    /// An act failed and the read after equals the read before.
    RefusedUnchanged {
        /// The act that failed.
        error: ActError,
        /// The read after, equal to the read before.
        after: Reading<R>,
    },
    /// An act failed and the two reads differ; the verdict claims no cause for the change.
    FailedChanged {
        /// The act that failed.
        error: ActError,
        /// The read before the acts.
        before: Reading<R>,
        /// The read after the acts.
        after: Reading<R>,
    },
    /// The read after could not be taken.
    Unreadable {
        /// The act that failed, `None` when every act was accepted.
        error: Option<ActError>,
        /// Why the read after was not taken.
        read: E,
    },
}

/// Judges a mutation from the read `before` its acts, the acts' result `acts`, the read `after`
/// them or why it was not taken, and what the verb expects of presence.
///
/// A failed read before is no verdict: the mutation returns it as its own error.
#[must_use]
pub fn judge<R: PartialEq, E>(
    before: Reading<R>,
    acts: Result<(), ActError>,
    after: Result<Reading<R>, E>,
    expectation: Expectation,
) -> Verdict<R, E> {
    if before == Reading::Missing {
        return Verdict::Absent;
    }
    let after = match after {
        Ok(after) => after,
        Err(read) => {
            return Verdict::Unreadable {
                error: acts.err(),
                read,
            };
        }
    };
    match acts {
        Ok(()) if expectation.contradicted_by(&after) => Verdict::Contradicted { after },
        Ok(()) => Verdict::Done { after },
        Err(error) if after == before => Verdict::RefusedUnchanged { error, after },
        Err(error) => Verdict::FailedChanged {
            error,
            before,
            after,
        },
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::core::error::Error;

    use super::*;

    fn failed() -> Result<(), ActError> {
        Err(ActError::from(Error::Backend("refused".to_owned())))
    }

    #[test]
    fn an_accepted_act_the_read_after_agrees_with_is_done() {
        let verdict = judge(
            Reading::Held(1),
            Ok(()),
            Ok::<_, &str>(Reading::Held(2)),
            Expectation::ShowsHeld,
        );
        assert!(matches!(
            verdict,
            Verdict::Done {
                after: Reading::Held(2)
            }
        ));
    }

    #[test]
    fn an_accepted_destroy_that_still_lists_the_object_is_contradicted() {
        let verdict = judge(
            Reading::Held(1),
            Ok(()),
            Ok::<_, &str>(Reading::Held(1)),
            Expectation::ShowsMissing,
        );
        assert!(matches!(
            verdict,
            Verdict::Contradicted {
                after: Reading::Held(1)
            }
        ));
    }

    #[test]
    fn a_missing_object_is_absent() {
        let verdict = judge::<i64, _>(
            Reading::Missing,
            Ok(()),
            Err("unread"),
            Expectation::ShowsEither,
        );
        assert!(matches!(verdict, Verdict::Absent));
    }

    #[test]
    fn a_failed_act_with_equal_reads_is_refused_unchanged() {
        let verdict = judge(
            Reading::Held(1),
            failed(),
            Ok::<_, &str>(Reading::Held(1)),
            Expectation::ShowsEither,
        );
        assert!(matches!(
            verdict,
            Verdict::RefusedUnchanged {
                after: Reading::Held(1),
                ..
            }
        ));
    }

    #[test]
    fn a_failed_act_with_differing_reads_is_failed_changed() {
        let verdict = judge(
            Reading::Held(1),
            failed(),
            Ok::<_, &str>(Reading::Missing),
            Expectation::ShowsMissing,
        );
        assert!(matches!(
            verdict,
            Verdict::FailedChanged {
                before: Reading::Held(1),
                after: Reading::Missing,
                ..
            }
        ));
    }

    #[test]
    fn a_read_after_that_cannot_be_taken_is_unreadable() {
        let accepted = judge(
            Reading::Held(1),
            Ok(()),
            Err("busy"),
            Expectation::ShowsEither,
        );
        assert!(matches!(
            accepted,
            Verdict::Unreadable {
                error: None,
                read: "busy"
            }
        ));
        let refused = judge(
            Reading::Held(1),
            failed(),
            Err("busy"),
            Expectation::ShowsEither,
        );
        assert!(matches!(
            refused,
            Verdict::Unreadable {
                error: Some(_),
                read: "busy"
            }
        ));
    }

    // Self-application: a read judged against itself after a failed act is refused unchanged.
    #[test]
    fn a_read_judged_against_itself_after_a_failed_act_is_refused_unchanged() {
        for expectation in [
            Expectation::ShowsHeld,
            Expectation::ShowsMissing,
            Expectation::ShowsEither,
        ] {
            for value in [1, 2] {
                let read = Reading::Held(value);
                let verdict = judge(
                    read.clone(),
                    failed(),
                    Ok::<_, &str>(read.clone()),
                    expectation,
                );
                assert!(
                    matches!(verdict, Verdict::RefusedUnchanged { after, .. } if after == read)
                );
            }
        }
    }
}
