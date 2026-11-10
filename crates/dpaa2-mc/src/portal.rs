//! Portal-backed observation over the typed send seam (mc-portal-backend design D13).
//!
//! Each method opens its own session, uses it, and closes it explicitly. No token is
//! cached across calls: a level-triggered observe reopens, and a cached token would go
//! stale against concurrent actors. Every command passes [`preflight`] before it is
//! sent, and every refusal is typed by [`judge`] (mc-portal-backend design D9).

use dpaa2_hal::{
    Carrier, Dpmac, DpmacAttributes, DpmacCounter, Family, Handle, McStatus, TransportRefusal,
    Verb,
    families::dpmac::{GetAttributes, GetCounter, GetMacAddr},
};

use crate::portal_judgment::{
    CapabilityMissing, HeldCapabilities, Refusal, RowFacts, errno_of, judge, preflight,
};

/// The allowlist rows of the dpmac observe path: `OPEN`, `CLOSE`, `GET_ATTR`,
/// `DPMAC_GET_MAC_ADDR`, and `DPMAC_GET_COUNTER` all carry `cap_net_admin: false`
/// (`data/dpaa2/lx2160a/gen/lx2160a.json`).
const DPMAC_READ_ROW: RowFacts = RowFacts {
    cap_net_admin: false,
};

/// Why a portal method failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortalError {
    /// The process lacks a capability the command needs; nothing was sent.
    CapabilityMissing(CapabilityMissing),
    /// The command was sent and refused.
    Refused(Refusal),
}

impl From<CapabilityMissing> for PortalError {
    fn from(missing: CapabilityMissing) -> Self {
        Self::CapabilityMissing(missing)
    }
}

/// One dpmac as the portal reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DpmacObservation {
    /// The `GET_ATTR` readback.
    pub attributes: DpmacAttributes,
    /// The MAC address in display order.
    pub mac: [u8; 6],
    /// The value of each requested counter, in request order.
    pub counters: Vec<(DpmacCounter, u64)>,
}

/// Read dpmac `id`'s attributes, MAC address, and `counters` in one session.
///
/// # Errors
/// Returns [`PortalError`] when a command is refused or a capability is missing; the
/// session is closed either way.
pub fn observe_dpmac(
    carrier: &mut impl Carrier,
    caps: HeldCapabilities,
    id: u32,
    counters: &[DpmacCounter],
) -> Result<DpmacObservation, PortalError> {
    session::<Dpmac, _, _>(carrier, caps, DPMAC_READ_ROW, id, |handle, carrier| {
        Ok(DpmacObservation {
            attributes: send(handle, carrier, caps, DPMAC_READ_ROW, GetAttributes)?,
            mac: send(handle, carrier, caps, DPMAC_READ_ROW, GetMacAddr)?,
            counters: counters
                .iter()
                .map(|&counter| {
                    send(handle, carrier, caps, DPMAC_READ_ROW, GetCounter(counter))
                        .map(|value| (counter, value))
                })
                .collect::<Result<_, _>>()?,
        })
    })
}

/// Open object `id` of family `F`, run `body` on the handle, and close it explicitly.
/// `row` holds the open and close rows' facts. When the close itself goes unanswered,
/// the handle drops, so hal records the leak for the journal to drain (mc-portal-backend design D10).
/// A `body` failure wins over a close failure.
fn session<F: Family, C: Carrier, T>(
    carrier: &mut C,
    caps: HeldCapabilities,
    row: RowFacts,
    id: u32,
    body: impl FnOnce(&mut Handle<F>, &mut C) -> Result<T, PortalError>,
) -> Result<T, PortalError> {
    let mut handle = settle(
        preflight(row, caps, || Handle::<F>::open(carrier, id))?,
        row,
        caps,
    )?;
    let used = body(&mut handle, carrier);
    let closed = preflight(row, caps, || handle.close(carrier))?;
    let closed = settle(closed.map_err(|(_leaked, refusal)| refusal), row, caps);
    let value = used?;
    closed?;
    Ok(value)
}

/// Send `verb` on `handle` after the preflight, and type its outcome.
fn send<V: Verb>(
    handle: &mut Handle<V::Family>,
    carrier: &mut impl Carrier,
    caps: HeldCapabilities,
    row: RowFacts,
    verb: V,
) -> Result<V::Readback, PortalError> {
    settle(
        preflight(row, caps, || handle.send(carrier, verb))?,
        row,
        caps,
    )
}

/// Type a nested seam outcome: a status in the answer is the firmware's own verdict,
/// and a carried refusal is judged from its errno.
fn settle<T>(
    outcome: Result<Result<T, McStatus>, TransportRefusal>,
    row: RowFacts,
    caps: HeldCapabilities,
) -> Result<T, PortalError> {
    match outcome {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(status)) => Err(PortalError::Refused(Refusal::Firmware(status))),
        Err(refusal) => Err(PortalError::Refused(judge(errno_of(&refusal), row, caps))),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Mutex, PoisonError};

    use dpaa2_hal::{CommandId, Frame, LeakRecord, ResponseFrame, drain_leaked_handles};

    use super::*;
    use crate::portal_judgment::Transport;

    /// The capture every fixture below reads from.
    const CAPTURE: &str = "models/board/V-DPDMUX-4/corpus/capture-01-step-1-staging-dry-run.mc";

    /// The token the captured `OPEN` of dpmac.17 minted, header bytes 4-5 of the answer
    /// (evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L217`).
    const TOKEN: u16 = 0x0111;

    const HELD: HeldCapabilities = HeldCapabilities { net_admin: true };

    /// The positive `EACCES` the kernel returns for a firmware `AUTH_ERR`.
    const EACCES: i32 = 13;

    /// One scripted MC answer: `declared` bytes written at params `at` under `token`.
    struct Reply {
        token: u16,
        at: usize,
        declared: &'static [u8],
    }

    /// A fake portal answering from a script. Each answer starts from the request's
    /// params, as the uapi hands the caller's buffer back, and overwrites only the
    /// declared bytes, so a decode reading an undeclared byte reads the echo.
    struct FakeMc {
        script: VecDeque<Result<Reply, TransportRefusal>>,
        sent: Vec<CommandId>,
    }

    impl FakeMc {
        fn new(script: impl IntoIterator<Item = Result<Reply, TransportRefusal>>) -> Self {
            Self {
                script: script.into_iter().collect(),
                sent: Vec::new(),
            }
        }
    }

    impl Carrier for FakeMc {
        fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
            self.sent.push(frame.command_id());
            let reply = self.script.pop_front().expect("a scripted answer")?;
            let mut answer = ResponseFrame::new(0, reply.token);
            for at in 0..56 {
                answer.set_param_u8(at, frame.param_u8(at));
            }
            for (offset, byte) in reply.declared.iter().enumerate() {
                answer.set_param_u8(reply.at + offset, *byte);
            }
            Ok(answer)
        }
    }

    /// A status-only answer under the session token.
    fn status_only() -> Reply {
        Reply {
            token: TOKEN,
            at: 0,
            declared: &[],
        }
    }

    /// The captured dpmac.17 session: open, attributes, MAC, two counters, close.
    fn captured_session() -> Vec<Result<Reply, TransportRefusal>> {
        vec![
            // evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L217`.
            Ok(status_only()),
            // evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L219`.
            Ok(Reply {
                token: TOKEN,
                at: 0,
                declared: &[0x04, 0x02, 0x11, 0x00, 0xe8, 0x03, 0x00, 0x00],
            }),
            // evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L223`.
            Ok(Reply {
                token: TOKEN,
                at: 2,
                declared: &[0x2d, 0x96, 0x04, 0xb4, 0x63, 0xd0],
            }),
            // evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L227`.
            Ok(Reply {
                token: TOKEN,
                at: 8,
                declared: &[0x3a, 0x13, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
            }),
            // evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L231`.
            Ok(Reply {
                token: TOKEN,
                at: 8,
                declared: &[0x00; 8],
            }),
            // evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L283`.
            Ok(status_only()),
        ]
    }

    /// Serializes the draining tests so one drain cannot take another's record.
    static DRAINING: Mutex<()> = Mutex::new(());

    /// Drains the leak registry and keeps the records carrying `token`.
    fn leaks_of(token: u16) -> Vec<LeakRecord> {
        drain_leaked_handles()
            .into_iter()
            .filter(|record| record.token == token)
            .collect()
    }

    #[test]
    fn dpmac_observation_decodes_the_captured_fields() {
        let _draining = DRAINING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut mc = FakeMc::new(captured_session());
        let counters = [DpmacCounter::IngAllFrame, DpmacCounter::IngErrFrame];
        let observed = observe_dpmac(&mut mc, HELD, 17, &counters).expect(CAPTURE);
        assert_eq!(
            observed,
            DpmacObservation {
                attributes: DpmacAttributes {
                    eth_if: 4,
                    link_type: 2,
                    id: 17,
                    max_rate: 1_000,
                },
                mac: [0xd0, 0x63, 0xb4, 0x04, 0x96, 0x2d],
                counters: vec![
                    (DpmacCounter::IngAllFrame, 4_922),
                    (DpmacCounter::IngErrFrame, 0)
                ],
            }
        );
        assert_eq!(
            mc.sent,
            [
                CommandId::v1(0x80c),
                CommandId::v1(0x004),
                CommandId::v1(0x0c5),
                CommandId::v1(0x0c4),
                CommandId::v1(0x0c4),
                CommandId::v1(0x800),
            ]
        );
        assert_eq!(leaks_of(TOKEN), []);
    }

    #[test]
    fn a_refused_verb_is_judged_and_the_session_still_closes() {
        let _draining = DRAINING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut mc = FakeMc::new([
            Ok(status_only()),
            Err(TransportRefusal::WhitelistDenied),
            Ok(status_only()),
        ]);
        assert_eq!(
            observe_dpmac(&mut mc, HELD, 17, &[]),
            Err(PortalError::Refused(Refusal::Firmware(McStatus::AuthError)))
        );
        assert_eq!(mc.sent.last(), Some(&CommandId::v1(0x800)));
        assert_eq!(leaks_of(TOKEN), []);
    }

    #[test]
    fn a_refused_open_is_judged_and_nothing_else_is_sent() {
        let refusal = TransportRefusal::Io(std::io::Error::from_raw_os_error(EACCES));
        let mut mc = FakeMc::new([Err(refusal)]);
        assert_eq!(
            observe_dpmac(&mut mc, HELD, 17, &[]),
            Err(PortalError::Refused(Refusal::Firmware(McStatus::AuthError)))
        );
        assert_eq!(mc.sent, [CommandId::v1(0x80c)]);
    }

    #[test]
    fn an_unanswered_close_records_the_leak() {
        let _draining = DRAINING.lock().unwrap_or_else(PoisonError::into_inner);
        let answered = || {
            Ok(Reply {
                token: 0x0999,
                at: 0,
                declared: &[],
            })
        };
        let mut mc = FakeMc::new([
            answered(),
            answered(),
            answered(),
            Err(TransportRefusal::Busy),
        ]);
        assert_eq!(
            observe_dpmac(&mut mc, HELD, 17, &[]).map(|_| ()),
            Err(PortalError::Refused(Refusal::Transport(Transport::Busy)))
        );
        assert_eq!(
            leaks_of(0x0999),
            [LeakRecord {
                family: "dpmac",
                token: 0x0999
            }]
        );
    }
}
