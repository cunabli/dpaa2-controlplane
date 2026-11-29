//! The refusal-equivalence vocabulary (mc-portal-backend design D14): the six verdicts
//! a restool leg and a portal leg of one refusal can stand in, and the reading of each
//! leg from its step's evidence (mc-portal-backend design D16). The error-surface
//! corpus replay checks its recorded rows against
//! [`holds`](crate::equivalence::holds); the live differential classifies step-keyed
//! pairs with [`classify`](crate::equivalence::classify). A pair no verdict covers is
//! a divergence, never a guess.

use dpaa2_api::contract::{Actuated, Evidence, PortalRefusal};
use dpaa2_hal::{Capabilities, McStatus};

use crate::portal::PortalError;
use crate::portal_backend::api_error;
use crate::portal_judgment::{
    CapabilityMissing, EBUSY, EPERM, ETIMEDOUT, HeldCapabilities, Refusal, Transport, judge,
};
use crate::restool::typed_run;
use crate::runner::RunOutcome;

/// How a restool leg and a portal leg of one refusal relate. Every class but
/// [`Equivalence::Equal`] is a recorded, explained divergence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Equivalence {
    /// Both legs type the same outcome.
    Equal,
    /// restool collapses an ambiguous errno to a guess; the portal keeps both
    /// candidates.
    AmbiguityPreserved,
    /// The portal types the refusal at its true seam (its capability preflight or the
    /// kernel fence) where restool reports a firmware error.
    NeverReachedTheFirmware,
    /// The portal types a refusal restool buries in a success exit.
    TypedOverSilentSuccess,
    /// Busy, from the kernel or the firmware; no userspace observer can tell which.
    KernelOrFirmwareBusy,
    /// Timed out, from the kernel or the firmware; no userspace observer can tell which.
    KernelOrFirmwareTimeout,
}

impl Equivalence {
    /// Every verdict, `Equal` first: the order [`classify`] tries them in.
    pub const ALL: [Self; 6] = [
        Self::Equal,
        Self::AmbiguityPreserved,
        Self::NeverReachedTheFirmware,
        Self::TypedOverSilentSuccess,
        Self::KernelOrFirmwareBusy,
        Self::KernelOrFirmwareTimeout,
    ];

    /// The verdict as the IR's error-surface rows spell it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Equal => "equal",
            Self::AmbiguityPreserved => "ambiguity-preserved",
            Self::NeverReachedTheFirmware => "never-reached-the-firmware",
            Self::TypedOverSilentSuccess => "typed-over-silent-success",
            Self::KernelOrFirmwareBusy => "kernel-or-firmware-busy",
            Self::KernelOrFirmwareTimeout => "kernel-or-firmware-timeout",
        }
    }

    /// The verdict an IR row's `verdict` field spells, if any.
    #[must_use]
    pub fn from_ir(verdict: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == verdict)
    }
}

/// One leg of a pair, read from a step's outcome and evidence.
#[derive(Debug)]
pub enum Leg {
    /// The step was carried.
    Carried,
    /// A restool run's refusal, typed by the shim's own parse ([`typed_run`]).
    Restool(dpaa2_api::core::error::Error),
    /// A portal refusal, re-derived from its facts ([`rebuild`]).
    Portal(PortalError),
    /// A refusal no evidence types (a not-carried step, an uncited guard): the api
    /// error's rendering.
    Untyped(String),
}

impl Leg {
    /// Reads one step's leg. A refusal is typed from the last evidence entry, never
    /// from the outcome alone (the twin-side re-derivation rule).
    #[must_use]
    pub fn of(actuated: &Actuated) -> Self {
        let error = match &actuated.outcome {
            Ok(Ok(_)) => return Self::Carried,
            Ok(Err(e)) | Err(e) => e,
        };
        match actuated.evidence.last() {
            Some(Evidence::Restool(run)) => {
                let args: Vec<&str> = run.argv.iter().map(String::as_str).collect();
                let out = RunOutcome {
                    stdout: run.stdout.clone(),
                    stderr: run.stderr.clone(),
                    code: run.code,
                };
                match typed_run(&args, &out) {
                    Err(typed) => Self::Restool(typed),
                    Ok(_) => Self::Untyped(format!("{error:?}")),
                }
            }
            Some(Evidence::Portal(refusal)) => {
                rebuild(refusal).map_or_else(|| Self::Untyped(format!("{error:?}")), Self::Portal)
            }
            None => Self::Untyped(format!("{error:?}")),
        }
    }

    /// The leg's api-error rendering, `None` when carried.
    fn rendered(&self) -> Option<String> {
        match self {
            Self::Carried => None,
            Self::Restool(e) => Some(format!("{e:?}")),
            // One leg reads one attempt, as `typed_run` reads one restool run.
            Self::Portal(p) => Some(format!("{:?}", api_error(*p, 1))),
            Self::Untyped(text) => Some(text.clone()),
        }
    }
}

/// The neutral facts of a typed portal refusal; [`rebuild`] inverts it.
#[must_use]
pub fn facts(error: PortalError) -> PortalRefusal {
    let mut facts = PortalRefusal {
        errno: None,
        status: None,
        capability_held: None,
        guard: None,
    };
    match error {
        PortalError::CapabilityMissing(_) => facts.capability_held = Some(false),
        PortalError::Guard(detail) => facts.guard = Some(detail.to_owned()),
        PortalError::Refused(Refusal::Firmware(status)) => facts.status = Some(status.code()),
        PortalError::Refused(Refusal::CapabilityGate) => {
            facts.errno = Some(EPERM);
            facts.capability_held = Some(false);
        }
        PortalError::Refused(
            Refusal::Transport(transport) | Refusal::Ambiguous { transport, .. },
        ) => {
            facts.errno = Some(match transport {
                Transport::Busy => EBUSY,
                Transport::TimedOut => ETIMEDOUT,
                Transport::Kernel(errno) => errno,
            });
        }
    }
    facts
}

/// Re-derives the typed portal refusal `facts` stand for, by the same static
/// disambiguation the portal applied (mc-portal-backend design D9). `None` for a guard
/// the portal does not cite.
#[must_use]
pub fn rebuild(facts: &PortalRefusal) -> Option<PortalError> {
    // judge reads only whether the held set contains the required one.
    let caps = HeldCapabilities {
        effective: if facts.capability_held == Some(false) {
            Capabilities::NONE
        } else {
            Capabilities::NET_ADMIN
        },
    };
    match (facts.errno, facts.status, &facts.guard) {
        (Some(errno), _, _) => Some(PortalError::Refused(judge(
            errno,
            Capabilities::NET_ADMIN,
            caps,
        ))),
        (None, Some(status), _) => Some(PortalError::Refused(Refusal::Firmware(
            McStatus::from_code(status),
        ))),
        (None, None, Some(guard)) => {
            crate::portal_backend::cited_guard(guard).map(PortalError::Guard)
        }
        (None, None, None) => Some(PortalError::CapabilityMissing(CapabilityMissing)),
    }
}

/// Whether `verdict` holds between the `restool` leg and the `portal` leg.
#[must_use]
pub fn holds(verdict: Equivalence, restool: &Leg, portal: &Leg) -> bool {
    // restool's reading of a refusal: its guessed status, or `None` for its untyped
    // fall-through line; anything else is no reading.
    let guess = match restool {
        Leg::Restool(dpaa2_api::core::error::Error::McStatus { status }) => Some(Some(*status)),
        Leg::Restool(dpaa2_api::core::error::Error::RestoolGuard { .. }) => Some(None),
        _ => None,
    };
    match verdict {
        Equivalence::Equal => restool.rendered() == portal.rendered(),
        Equivalence::AmbiguityPreserved => matches!(
            portal,
            Leg::Portal(PortalError::Refused(Refusal::Ambiguous { firmware, .. }))
                if guess == Some(firmware.map(McStatus::code))
        ),
        Equivalence::NeverReachedTheFirmware => {
            guess.is_some()
                && matches!(
                    portal,
                    Leg::Portal(
                        PortalError::CapabilityMissing(_)
                            | PortalError::Refused(
                                Refusal::CapabilityGate | Refusal::Transport(Transport::Kernel(_))
                            )
                    )
                )
        }
        Equivalence::TypedOverSilentSuccess => {
            matches!(restool, Leg::Carried) && matches!(portal, Leg::Portal(_))
        }
        Equivalence::KernelOrFirmwareBusy => {
            guess.is_some()
                && matches!(
                    portal,
                    Leg::Portal(PortalError::Refused(Refusal::Transport(Transport::Busy)))
                )
        }
        Equivalence::KernelOrFirmwareTimeout => {
            guess.is_some()
                && matches!(
                    portal,
                    Leg::Portal(PortalError::Refused(Refusal::Transport(
                        Transport::TimedOut
                    )))
                )
        }
    }
}

/// The verdict the pair stands in, `Equal` tried first; `None` is a divergence.
#[must_use]
pub fn classify(restool: &Leg, portal: &Leg) -> Option<Equivalence> {
    Equivalence::ALL
        .into_iter()
        .find(|&v| holds(v, restool, portal))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Facts round-trip: every judged refusal, under both capability contexts, rebuilds
    /// to itself, as do the preflight, the cited guard, and an answer-frame status.
    #[test]
    fn facts_rebuild_the_typed_refusal_losslessly() {
        for caps in [Capabilities::NET_ADMIN, Capabilities::NONE] {
            let held = HeldCapabilities { effective: caps };
            for errno in 0..=600 {
                let judged = PortalError::Refused(judge(errno, Capabilities::NET_ADMIN, held));
                assert_eq!(rebuild(&facts(judged)), Some(judged), "errno {errno}");
            }
        }
        for error in [
            PortalError::CapabilityMissing(CapabilityMissing),
            PortalError::Refused(Refusal::Firmware(McStatus::Unknown(0x42))),
            PortalError::Guard(
                crate::portal_backend::cited_guard(
                    "Cannot set MAC address when DPNI_OPT_NO_MAC_FILTER is set!",
                )
                .unwrap(),
            ),
        ] {
            assert_eq!(rebuild(&facts(error)), Some(error));
        }
        let uncited = PortalRefusal {
            guard: Some("dpni.3 cannot be destroyed".to_owned()),
            ..facts(PortalError::CapabilityMissing(CapabilityMissing))
        };
        assert_eq!(
            rebuild(&PortalRefusal {
                capability_held: None,
                ..uncited
            }),
            None
        );
    }

    /// A pair no verdict covers is a divergence: two different firmware refusals.
    #[test]
    fn an_unexplained_pair_classifies_as_nothing() {
        let restool = Leg::Restool(dpaa2_api::core::error::Error::McStatus { status: 0x4 });
        let portal = Leg::Portal(PortalError::Refused(Refusal::Firmware(
            McStatus::ConfigError,
        )));
        assert_eq!(classify(&restool, &portal), None);
        let same = Leg::Portal(PortalError::Refused(Refusal::Firmware(
            McStatus::NoPrivilege,
        )));
        assert_eq!(classify(&restool, &same), Some(Equivalence::Equal));
        assert_eq!(
            classify(&Leg::Carried, &Leg::Carried),
            Some(Equivalence::Equal)
        );
    }
}
