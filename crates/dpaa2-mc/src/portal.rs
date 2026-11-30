//! Portal-backed observation over the typed send seam (mc-portal-backend design D13).
//!
//! Each method opens its own session, uses it, and closes it explicitly. No token is
//! cached across calls: a level-triggered observe reopens, and a cached token would go
//! stale against concurrent actors. Every command passes [`preflight`] before it is
//! sent, and every refusal is typed by [`judge`] (mc-portal-backend design D9).
//!
//! `observe` is the census engine: it walks the container tree from the root and asks
//! one plug per carried family for that family's detail and links. A family without a
//! plug still appears in the census as its object row.

use dpaa2_hal::{
    Capabilities, Carrier, Dpmac, DpmacAttributes, DpmacCounter, Dpni, DpniAttributes, Dprc,
    DprcConnection, DprcObject, Endpoint, Family, Handle, McStatus, ObjectType, SESSION_REQUIRES,
    TransportRefusal, Verb,
    families::dpmac::{GetAttributes, GetCounter, GetMacAddr},
    families::dpni,
    families::dprc::{GetConnection, GetObj, GetObjCount},
};

use crate::portal_judgment::{
    CapabilityMissing, HeldCapabilities, Refusal, errno_of, judge, preflight,
};

/// Why a portal method failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortalError {
    /// The process lacks a capability the command needs; nothing was sent.
    CapabilityMissing(CapabilityMissing),
    /// The command was sent and refused.
    Refused(Refusal),
    /// A cited restool client guard refused before the guarded verb was sent; the text
    /// is restool's own message.
    Guard(&'static str),
}

impl From<CapabilityMissing> for PortalError {
    fn from(missing: CapabilityMissing) -> Self {
        Self::CapabilityMissing(missing)
    }
}

/// The objects one container lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerCensus {
    /// The container's dprc id.
    pub id: u32,
    /// Every `GET_OBJ` row, in index order.
    pub objects: Vec<DprcObject>,
}

/// One object a family plug read: its detail and the far end of each interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observed<D> {
    /// The object id.
    pub id: u32,
    /// What the family plug read.
    pub detail: D,
    /// The `GET_CONNECTION` answer of each interface, in interface order.
    pub links: Vec<DprcConnection>,
}

/// The board as one `observe` call read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Census {
    /// Every container reached from the root, the root first.
    pub containers: Vec<ContainerCensus>,
    /// Every dpmac, read by its plug.
    pub dpmacs: Vec<Observed<DpmacDetail>>,
    /// Every dpni, read by its plug.
    pub dpnis: Vec<Observed<DpniDetail>>,
}

impl Census {
    /// The id of the container that lists object `id` of family `F`. The root
    /// container has no parent. This is a lookup over one settled walk, not restool's
    /// recursive search.
    #[must_use]
    pub fn parent_of<F: Family>(&self, id: u32) -> Option<u32> {
        parent_in(&self.containers, id, listed_as::<F>)
    }
}

/// The id of the container in `containers` whose `listed` row is object `id`.
pub(crate) fn parent_in(
    containers: &[ContainerCensus],
    id: u32,
    listed: impl Fn(&DprcObject) -> bool,
) -> Option<u32> {
    containers
        .iter()
        .find(|container| {
            container
                .objects
                .iter()
                .any(|row| row.id == id && listed(row))
        })
        .map(|container| container.id)
}

/// Whether `row`'s NUL-padded type field names family `F`.
pub(crate) fn listed_as<F: Family>(row: &DprcObject) -> bool {
    names::<F>(&row.obj_type)
}

/// Whether a NUL-padded type field names family `F`.
pub(crate) fn names<F: Family>(field: &[u8; 16]) -> bool {
    field.split(|&byte| byte == 0).next() == Some(F::NAME.as_bytes())
}

/// Walk the container tree from dprc `root`: each container's object rows, then each
/// plugged family's detail and links. Each container is one dprc session, and each
/// plugged object one session of its own family inside it.
///
/// # Errors
/// Returns the first [`PortalError`]; every session opened before it is closed.
pub(crate) fn observe(
    carrier: &mut impl NamedCarrier,
    caps: HeldCapabilities,
    root: u32,
) -> Result<Census, PortalError> {
    let mut dpmacs = Vec::new();
    let mut dpnis = Vec::new();
    let containers = walk(carrier, caps, root, |dprc, carrier, objects| {
        dpmacs.extend(observe_family::<DpmacObserver, _>(
            dprc, carrier, caps, objects,
        )?);
        dpnis.extend(observe_family::<DpniObserver, _>(
            dprc, carrier, caps, objects,
        )?);
        Ok(())
    })?;
    Ok(Census {
        containers,
        dpmacs,
        dpnis,
    })
}

/// Walk the container tree from dprc `root`, reading each container's object rows in
/// one dprc session and running `each` on that session before it closes.
pub(crate) fn walk<C: NamedCarrier>(
    carrier: &mut C,
    caps: HeldCapabilities,
    root: u32,
    mut each: impl FnMut(&mut Handle<Dprc>, &mut C, &[DprcObject]) -> Result<(), PortalError>,
) -> Result<Vec<ContainerCensus>, PortalError> {
    let mut containers: Vec<ContainerCensus> = Vec::new();
    let mut pending = vec![root];
    while let Some(container) = pending.pop() {
        // The MC keeps containers a tree; this guard stops a looping answer anyway.
        if containers.iter().any(|seen| seen.id == container) {
            continue;
        }
        let objects = session::<Dprc, _, _>(carrier, caps, container, |dprc, carrier| {
            let count = send(dprc, carrier, caps, GetObjCount)?;
            let objects = (0..count)
                .map(|index| send(dprc, carrier, caps, GetObj(index)))
                .collect::<Result<Vec<_>, _>>()?;
            each(dprc, carrier, &objects)?;
            Ok(objects)
        })?;
        pending.extend(
            objects
                .iter()
                .filter(|row| listed_as::<Dprc>(row))
                .map(|row| row.id),
        );
        containers.push(ContainerCensus {
            id: container,
            objects,
        });
    }
    Ok(containers)
}

/// A per-family census plug: how the engine reads one carried family's objects.
trait FamilyObserver {
    /// The family the plug opens.
    type Family: Family;
    /// What the plug reads from one object.
    type Detail;
    /// The family as a dprc endpoint names it.
    const OBJECT: ObjectType;
    /// How many link interfaces one object has.
    const INTERFACES: u16;

    /// Read the detail through an open session.
    fn read_detail<C: NamedCarrier>(
        handle: &mut Handle<Self::Family>,
        carrier: &mut C,
        caps: HeldCapabilities,
    ) -> Result<Self::Detail, PortalError>;
}

/// Read every `rows` object of `P`'s family: its detail in its own session, then the
/// far end of each interface on the container's `dprc` session.
fn observe_family<P: FamilyObserver, C: NamedCarrier>(
    dprc: &mut Handle<Dprc>,
    carrier: &mut C,
    caps: HeldCapabilities,
    rows: &[DprcObject],
) -> Result<Vec<Observed<P::Detail>>, PortalError> {
    rows.iter()
        .filter(|row| listed_as::<P::Family>(row))
        .map(|row| {
            let detail = session::<P::Family, _, _>(carrier, caps, row.id, |handle, carrier| {
                P::read_detail(handle, carrier, caps)
            })?;
            let links = (0..P::INTERFACES)
                .map(|interface| {
                    let end = Endpoint {
                        object: P::OBJECT,
                        id: row.id,
                        interface,
                    };
                    send(dprc, carrier, caps, GetConnection(end))
                })
                .collect::<Result<_, _>>()?;
            Ok(Observed {
                id: row.id,
                detail,
                links,
            })
        })
        .collect()
}

/// What the census reads from one dpmac.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpmacDetail {
    /// The `GET_ATTR` readback.
    pub attributes: DpmacAttributes,
    /// The MAC address in display order.
    pub mac: [u8; 6],
}

/// The dpmac plug: attributes and MAC, one link interface.
enum DpmacObserver {}

impl FamilyObserver for DpmacObserver {
    type Family = Dpmac;
    type Detail = DpmacDetail;
    const OBJECT: ObjectType = ObjectType::Dpmac;
    const INTERFACES: u16 = 1;

    fn read_detail<C: NamedCarrier>(
        handle: &mut Handle<Dpmac>,
        carrier: &mut C,
        caps: HeldCapabilities,
    ) -> Result<DpmacDetail, PortalError> {
        Ok(DpmacDetail {
            attributes: send(handle, carrier, caps, GetAttributes)?,
            mac: send(handle, carrier, caps, GetMacAddr)?,
        })
    }
}

/// What the census reads from one dpni.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpniDetail {
    /// The `GET_ATTR` readback.
    pub attributes: DpniAttributes,
    /// The primary MAC address in display order.
    pub mac: [u8; 6],
}

/// The dpni plug: attributes and primary MAC. It reads no links: a dpni's far end is
/// already the dpmac plug's link read, which `connected_to` joins on.
enum DpniObserver {}

impl FamilyObserver for DpniObserver {
    type Family = Dpni;
    type Detail = DpniDetail;
    const OBJECT: ObjectType = ObjectType::Dpni;
    const INTERFACES: u16 = 0;

    fn read_detail<C: NamedCarrier>(
        handle: &mut Handle<Dpni>,
        carrier: &mut C,
        caps: HeldCapabilities,
    ) -> Result<DpniDetail, PortalError> {
        Ok(DpniDetail {
            attributes: send(handle, carrier, caps, dpni::GetAttributes)?,
            mac: send(handle, carrier, caps, dpni::GetPrimaryMac)?,
        })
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
pub(crate) fn observe_dpmac(
    carrier: &mut impl NamedCarrier,
    caps: HeldCapabilities,
    id: u32,
    counters: &[DpmacCounter],
) -> Result<DpmacObservation, PortalError> {
    session::<Dpmac, _, _>(carrier, caps, id, |handle, carrier| {
        let DpmacDetail { attributes, mac } = DpmacObserver::read_detail(handle, carrier, caps)?;
        Ok(DpmacObservation {
            attributes,
            mac,
            counters: counters
                .iter()
                .map(|&counter| {
                    send(handle, carrier, caps, GetCounter(counter)).map(|value| (counter, value))
                })
                .collect::<Result<_, _>>()?,
        })
    })
}

/// Open object `id` of family `F`, run `body` on the handle, and close it explicitly.
/// The open and close need [`SESSION_REQUIRES`]. When the close itself goes unanswered,
/// the handle drops, so hal records the leak for the journal to drain (mc-portal-backend design D10).
/// A `body` failure wins over a close failure.
pub(crate) fn session<F: Family, C: NamedCarrier, T>(
    carrier: &mut C,
    caps: HeldCapabilities,
    id: u32,
    body: impl FnOnce(&mut Handle<F>, &mut C) -> Result<T, PortalError>,
) -> Result<T, PortalError> {
    carrier.note(F::NAME, "open");
    let mut handle = settle(
        preflight(SESSION_REQUIRES, caps, || Handle::<F>::open(carrier, id))?,
        SESSION_REQUIRES,
        caps,
    )?;
    let used = body(&mut handle, carrier);
    carrier.note(F::NAME, "close");
    let closed = preflight(SESSION_REQUIRES, caps, || handle.close(carrier))?;
    let closed = settle(
        closed.map_err(|(_leaked, refusal)| refusal),
        SESSION_REQUIRES,
        caps,
    );
    let value = used?;
    closed?;
    Ok(value)
}

/// A carrier the send seam tells which verb it carries next, so a tee can name the
/// pair it records from the types (ADR-0027, mc-portal-backend design D10). The
/// default ignores the names.
pub(crate) trait NamedCarrier: Carrier {
    /// Name the next carried frame by its ledger id halves, `family.verb`.
    fn note(&mut self, _family: &'static str, _verb: &'static str) {}
}

/// Send `verb` on `handle` after the preflight against [`Verb::REQUIRES`], and type its outcome.
pub(crate) fn send<V: Verb>(
    handle: &mut Handle<V::Family>,
    carrier: &mut impl NamedCarrier,
    caps: HeldCapabilities,
    verb: V,
) -> Result<V::Readback, PortalError> {
    carrier.note(V::SUBJECT, V::NAME);
    settle(
        preflight(V::REQUIRES, caps, || handle.send(carrier, verb))?,
        V::REQUIRES,
        caps,
    )
}

/// Type a nested seam outcome: a status in the answer is the firmware's own verdict,
/// and a carried refusal is judged from its errno.
pub(crate) fn settle<T>(
    outcome: Result<Result<T, McStatus>, TransportRefusal>,
    required: Capabilities,
    caps: HeldCapabilities,
) -> Result<T, PortalError> {
    match outcome {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(status)) => Err(PortalError::Refused(Refusal::Firmware(status))),
        Err(refusal) => Err(PortalError::Refused(judge(
            errno_of(&refusal),
            required,
            caps,
        ))),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Mutex, PoisonError};

    use dpaa2_hal::{CommandId, Dpio, Frame, LeakRecord, ResponseFrame, drain_leaked_handles};

    use super::*;
    use crate::portal_judgment::Transport;

    /// The capture every fixture below reads from.
    const CAPTURE: &str = "models/board/V-DPDMUX-4/corpus/capture-01-step-1-staging-dry-run.mc";

    /// The token the captured `OPEN` of dpmac.17 minted, header bytes 4-5 of the answer
    /// (evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L217`).
    const TOKEN: u16 = 0x0111;

    const HELD: HeldCapabilities = HeldCapabilities {
        effective: Capabilities::NET_ADMIN,
    };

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

    impl NamedCarrier for FakeMc {}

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

    /// A `GET_OBJ` answer's declared params 4..56: captured bytes 4..24, then the type
    /// and label fields, NUL-padded as captured.
    const fn obj_row(head: [u8; 20], obj_type: &[u8], label: &[u8]) -> [u8; 52] {
        let mut row = [0; 52];
        let mut i = 0;
        while i < 20 {
            row[i] = head[i];
            i += 1;
        }
        let mut i = 0;
        while i < obj_type.len() {
            row[20 + i] = obj_type[i];
            i += 1;
        }
        let mut i = 0;
        while i < label.len() {
            row[36 + i] = label[i];
            i += 1;
        }
        row
    }

    /// evidence `V-DPDMUX-4/capture-00-selftest@L13`.
    const ROW_DPMAC_17: [u8; 52] = obj_row(
        [
            0x11, 0x00, 0x00, 0x00, 0x57, 0x19, 0x01, 0x00, 0x03, 0x00, 0x00, 0x00, 0x04, 0x00,
            0x0a, 0x00, 0x00, 0x00, 0x00, 0x00,
        ],
        b"dpmac",
        b"",
    );
    /// evidence `V-DPDMUX-4/capture-03-step-5-status-detail@L3433`.
    const ROW_DPRC_2: [u8; 52] = obj_row(
        [
            0x02, 0x00, 0x00, 0x00, 0x57, 0x19, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x06, 0x00,
            0x07, 0x00, 0x00, 0x00, 0x00, 0x00,
        ],
        b"dprc",
        b"remote",
    );
    /// evidence `V-DPDMUX-4/capture-00-selftest@L9`; state 0x7 carries the undocumented
    /// 0x4 bit.
    const ROW_DPNI_0: [u8; 52] = obj_row(
        [
            0x00, 0x00, 0x00, 0x00, 0x57, 0x19, 0x01, 0x00, 0x07, 0x00, 0x00, 0x00, 0x08, 0x00,
            0x05, 0x00, 0x00, 0x00, 0x00, 0x00,
        ],
        b"dpni",
        b"",
    );
    /// The seven rows of dprc.2, evidence
    /// `V-DPDMUX-4/capture-03-step-5-status-detail@L3451` through `@L3463`.
    const CHILD_ROWS: [[u8; 52]; 7] = [
        obj_row(
            [
                0x01, 0x00, 0x00, 0x00, 0x57, 0x19, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x08, 0x00,
                0x05, 0x00, 0x00, 0x00, 0x00, 0x00,
            ],
            b"dpni",
            b"wan",
        ),
        obj_row(
            [
                0x03, 0x00, 0x00, 0x00, 0x57, 0x19, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x00,
                0x04, 0x00, 0x00, 0x00, 0x00, 0x00,
            ],
            b"dpbp",
            b"remote",
        ),
        obj_row(
            [
                0x02, 0x00, 0x00, 0x00, 0x57, 0x19, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x00,
                0x04, 0x00, 0x00, 0x00, 0x00, 0x00,
            ],
            b"dpbp",
            b"remote",
        ),
        obj_row(
            [
                0x48, 0x00, 0x00, 0x00, 0x57, 0x19, 0x01, 0x01, 0x02, 0x00, 0x00, 0x00, 0x04, 0x00,
                0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
            ],
            b"dpmcp",
            b"remote",
        ),
        obj_row(
            [
                0x11, 0x00, 0x00, 0x00, 0x57, 0x19, 0x01, 0x03, 0x02, 0x00, 0x00, 0x00, 0x04, 0x00,
                0x03, 0x00, 0x00, 0x00, 0x00, 0x00,
            ],
            b"dpio",
            b"remote",
        ),
        obj_row(
            [
                0x10, 0x00, 0x00, 0x00, 0x57, 0x19, 0x01, 0x03, 0x02, 0x00, 0x00, 0x00, 0x04, 0x00,
                0x03, 0x00, 0x00, 0x00, 0x00, 0x00,
            ],
            b"dpio",
            b"remote",
        ),
        obj_row(
            [
                0x20, 0x00, 0x00, 0x00, 0x57, 0x19, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x00,
                0x03, 0x00, 0x00, 0x00, 0x00, 0x00,
            ],
            b"dpcon",
            b"remote",
        ),
    ];

    /// An answer under `token` writing `declared` at params `at`.
    fn reply(token: u16, at: usize, declared: &'static [u8]) -> Reply {
        Reply {
            token,
            at,
            declared,
        }
    }

    /// The root dprc.1 token, evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L207`.
    const ROOT: u16 = 0x0093;
    /// The dprc.2 token, evidence `V-DPDMUX-4/capture-03-step-5-status-detail@L3447`.
    const CHILD: u16 = 0x0139;

    /// The dpni.0 session token, evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1349`.
    const DPNI_0: u16 = 0x03d5;
    /// The dpni.1 session token, evidence
    /// `V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L26777`.
    const DPNI_1: u16 = 0x0085;

    /// A dpni session: open, attributes, primary MAC, close, all under `token`.
    fn dpni_session(
        token: u16,
        attributes: &'static [u8],
        mac: &'static [u8],
    ) -> [Result<Reply, TransportRefusal>; 4] {
        [
            Ok(reply(token, 0, &[])),
            Ok(reply(token, 0, attributes)),
            Ok(reply(token, 2, mac)),
            Ok(reply(token, 0, &[])),
        ]
    }

    /// A census of root dprc.1 listing dpmac.17, dprc.2, and dpni.0, then dprc.2's
    /// seven objects. Every answer field is captured; only the root count is not. The
    /// dpni sessions are restool's `dpni info` reads of the same dpnis, from the captures
    /// cited at each.
    fn captured_census() -> Vec<Result<Reply, TransportRefusal>> {
        let mut script = vec![
            Ok(reply(ROOT, 0, &[])),
            // Synthetic: the captured root lists 97 objects (`@L209`); three keep the
            // script short.
            Ok(reply(ROOT, 4, &[0x03, 0x00, 0x00, 0x00])),
            Ok(reply(ROOT, 4, &ROW_DPMAC_17)),
            Ok(reply(ROOT, 4, &ROW_DPRC_2)),
            Ok(reply(ROOT, 4, &ROW_DPNI_0)),
        ];
        // The dpmac.17 session, `@L217` through `@L223` and `@L283`.
        // The census reads no counters, so the two counter answers drop.
        let mut dpmac = captured_session();
        dpmac.drain(3..5);
        script.extend(dpmac);
        script.extend([
            // evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L225`: dpni.0
            // interface 0, link up.
            Ok(reply(
                ROOT,
                24,
                &[
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x64, 0x70, 0x6e, 0x69, 0x00,
                    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00,
                    0x00, 0x00,
                ],
            )),
        ]);
        // evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1349` (open), `@L1351`,
        // `@L1359`, `@L1377` (close).
        script.extend(dpni_session(
            DPNI_0,
            &[
                0x00, 0x00, 0x00, 0x00, 0x10, 0x01, 0x10, 0x01, 0x00, 0x01, 0x00, 0x00, 0x40, 0x00,
                0x00, 0x00, 0x00, 0x38, 0x00, 0x0c, 0x01,
            ],
            &[0x2d, 0x96, 0x04, 0xb4, 0x63, 0xd0],
        ));
        script.extend([
            // evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L285`.
            Ok(reply(ROOT, 0, &[])),
            Ok(reply(CHILD, 0, &[])),
            // evidence `V-DPDMUX-4/capture-03-step-5-status-detail@L3449`.
            Ok(reply(CHILD, 4, &[0x07, 0x00, 0x00, 0x00])),
        ]);
        script.extend(CHILD_ROWS.iter().map(|row| Ok(reply(CHILD, 4, row))));
        // evidence `V-DPDMUX-4/capture-02-step-2-shared-uplink-converge@L26777` (open),
        // `@L26779`, `@L26787`, `@L26835` (close).
        script.extend(dpni_session(
            DPNI_1,
            &[
                0xd8, 0x01, 0x00, 0x80, 0x01, 0x08, 0x10, 0x10, 0x10, 0x01, 0x40, 0x00, 0x01, 0x00,
                0x08, 0x00, 0x18, 0x38, 0x00, 0x0c, 0x01,
            ],
            &[0x00; 6],
        ));
        // evidence `V-DPDMUX-4/capture-03-step-5-status-detail@L3465`.
        script.push(Ok(reply(CHILD, 0, &[])));
        script
    }

    /// `text` NUL-padded to a 16-byte field.
    fn field(text: &str) -> [u8; 16] {
        let mut padded = [0; 16];
        padded[..text.len()].copy_from_slice(text.as_bytes());
        padded
    }

    #[test]
    fn a_full_census_decodes_the_captured_fields() {
        let _draining = DRAINING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut mc = FakeMc::new(captured_census());
        let census = observe(&mut mc, HELD, 1).expect("the scripted census");
        assert!(mc.script.is_empty(), "every scripted answer is consumed");

        let ids: Vec<_> = census.containers.iter().map(|c| c.id).collect();
        assert_eq!(ids, [1, 2]);
        let root = &census.containers[0].objects;
        assert_eq!(
            root[0],
            DprcObject {
                id: 17,
                vendor: 0x1957,
                irq_count: 1,
                region_count: 0,
                state: 0x3,
                version_major: 4,
                version_minor: 10,
                flags: 0,
                obj_type: field("dpmac"),
                label: [0; 16],
            }
        );
        assert_eq!(root[1].label, field("remote"));
        assert_eq!(root[2].state, 0x7, "the undocumented 0x4 bit is kept");
        let child: Vec<_> = census.containers[1]
            .objects
            .iter()
            .map(|row| (row.obj_type, row.id))
            .collect();
        assert_eq!(
            child,
            [
                (field("dpni"), 1),
                (field("dpbp"), 3),
                (field("dpbp"), 2),
                (field("dpmcp"), 0x48),
                (field("dpio"), 17),
                (field("dpio"), 16),
                (field("dpcon"), 32),
            ]
        );

        assert_eq!(
            census.dpmacs,
            [Observed {
                id: 17,
                detail: DpmacDetail {
                    attributes: DpmacAttributes {
                        eth_if: 4,
                        link_type: 2,
                        id: 17,
                        max_rate: 1_000,
                    },
                    mac: [0xd0, 0x63, 0xb4, 0x04, 0x96, 0x2d],
                },
                links: vec![DprcConnection {
                    ep2_id: 0,
                    ep2_interface_id: 0,
                    ep2_type: field("dpni"),
                    state: 1,
                }],
            }]
        );

        assert_eq!(census.parent_of::<Dpmac>(17), Some(1));
        assert_eq!(census.parent_of::<Dprc>(2), Some(1));
        assert_eq!(census.parent_of::<Dpio>(16), Some(2));
        assert_eq!(census.parent_of::<Dprc>(1), None);

        let open_dprc = CommandId::v1(0x805);
        let get_obj = CommandId::v1(0x15a);
        let close = CommandId::v1(0x800);
        let mut expected = vec![open_dprc, CommandId::v1(0x159), get_obj, get_obj, get_obj];
        expected.extend([
            CommandId::v1(0x80c),
            CommandId::v1(0x004),
            CommandId::v1(0x0c5),
            close,
            CommandId::v1(0x16c),
        ]);
        let dpni_session = [
            Dpni::OPEN,
            dpni::GetAttributes::ID,
            dpni::GetPrimaryMac::ID,
            close,
        ];
        expected.extend(dpni_session);
        expected.extend([close, open_dprc, CommandId::v1(0x159)]);
        expected.extend([get_obj; 7]);
        expected.extend(dpni_session);
        expected.push(close);
        assert_eq!(mc.sent, expected);
        for token in [ROOT, TOKEN, CHILD, DPNI_0, DPNI_1] {
            assert_eq!(leaks_of(token), []);
        }
    }

    // Each dpni's session reads its attributes and primary MAC and no links.
    #[test]
    fn a_census_dpni_carries_its_attributes_and_mac() {
        let _draining = DRAINING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut mc = FakeMc::new(captured_census());
        let census = observe(&mut mc, HELD, 1).expect("the scripted census");
        let dpnis: Vec<_> = census
            .dpnis
            .iter()
            .map(|dpni| {
                assert_eq!(dpni.links, [], "the dpni plug reads no links");
                (
                    dpni.id,
                    dpni.detail.attributes.num_queues,
                    dpni.detail.attributes.options,
                    dpni.detail.mac,
                )
            })
            .collect();
        assert_eq!(
            dpnis,
            [
                (0, 16, 0, [0xd0, 0x63, 0xb4, 0x04, 0x96, 0x2d]),
                (1, 1, 0x8000_01d8, [0; 6]),
            ]
        );
    }

    #[test]
    fn a_refused_census_read_closes_the_container_session() {
        let _draining = DRAINING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut mc = FakeMc::new([
            Ok(reply(ROOT, 0, &[])),
            Err(TransportRefusal::Busy),
            Ok(reply(ROOT, 0, &[])),
        ]);
        assert_eq!(
            observe(&mut mc, HELD, 1),
            Err(PortalError::Refused(Refusal::Transport(Transport::Busy)))
        );
        assert_eq!(mc.sent.last(), Some(&CommandId::v1(0x800)));
        assert_eq!(leaks_of(ROOT), []);
    }
}
