//! The journal→action lift (ADR-0025 §1/§2): a recorded portal run's journal becomes a trace
//! over the lifecycle (core machine) action alphabet, each step's emitted verbs resolved
//! against the ioctl-policy module in the same pass.
//!
//! The lift maps only what the journal carries. Objects keep their MC-observed ids as model
//! ids (the identity binding `Binding::seed` gives boot objects); an entry whose operand the
//! journal under-determines stops the lift rather than defaulting it
//! (trace-consolidation design D7).

use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::plan::rollback::{ActuationRecord, RunJournal};

use crate::board::adapter::{EndpointRef, Family, ModelAction, ObjRef};
use crate::board::ioctlpolicy::{verb_verdict, verbs_of};

/// One lifted step: the model action a journal entry maps to and its emitted verbs, each
/// with the verdict text recomputed from the whitelist (ADR-0025 §1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiftedStep {
    /// The core-machine action with its operands.
    pub action: ModelAction,
    /// The `<fam> <verb>` keys `verbs_of` resolves for the action, beside their verdicts.
    pub verbs: Vec<(String, &'static str)>,
}

/// The journal entry the lift stopped at: its position, its record, and why the alphabet or
/// the policy cannot carry it (trace-consolidation design D7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiftError {
    /// The entry's position in the journal.
    pub index: usize,
    /// The unliftable record.
    pub record: ActuationRecord,
    /// What the alphabet or the policy cannot express.
    pub reason: String,
}

/// Lifts `journal` entry by entry, stopping at the first entry with no model action or with
/// a verb the policy does not accept (ADR-0025 §1/§2).
///
/// # Errors
///
/// Returns the first unliftable entry as a [`LiftError`].
pub fn lift(journal: &RunJournal) -> Result<Vec<LiftedStep>, LiftError> {
    journal
        .iter()
        .enumerate()
        .map(|(index, record)| {
            lift_step(record).map_err(|reason| LiftError {
                index,
                record: *record,
                reason,
            })
        })
        .collect()
}

fn lift_step(record: &ActuationRecord) -> Result<LiftedStep, String> {
    let action = action_of(record)?;
    let verbs = verbs_of(&action)
        .into_iter()
        .map(|key| match verb_verdict(&key) {
            Some(v) if v.starts_with("accepted") => Ok((key, v)),
            Some(v) => Err(format!("verb `{key}` is {v}")),
            None => Err(format!("verb `{key}` has no policy row")),
        })
        .collect::<Result<_, _>>()?;
    Ok(LiftedStep { action, verbs })
}

fn action_of(record: &ActuationRecord) -> Result<ModelAction, String> {
    let create = |fam, container: Option<DprcId>| ModelAction::CreateObject {
        fam,
        container: dprc(container.unwrap_or(DprcId::ROOT)),
    };
    Ok(match *record {
        ActuationRecord::DpniCreated { container, .. } => create(Family::Dpni, container),
        ActuationRecord::PoolObjectCreated { object, container }
        | ActuationRecord::DpseciCreated { object, container }
        | ActuationRecord::DpswCreated { object, container }
        | ActuationRecord::DpdmuxCreated { object, container } => {
            create(object.family(), container)
        }
        ActuationRecord::DprcCreated { .. } => {
            return Err("the journal does not record the parent container".into());
        }
        ActuationRecord::Connected {
            ancestor,
            dpni,
            peer,
        } => {
            root_ancestor(ancestor)?;
            ModelAction::ConnectEdge {
                a: EndpointRef {
                    obj: obj(ObjectRef::new(Family::Dpni, dpni.into_inner())),
                    port: 0,
                },
                b: single_port(peer)?,
            }
        }
        ActuationRecord::SwitchPortConnected {
            ancestor,
            dpsw,
            ifx,
            peer,
        } => {
            root_ancestor(ancestor)?;
            ModelAction::ConnectEdge {
                a: EndpointRef {
                    obj: obj(dpsw),
                    port: ifx,
                },
                b: single_port(peer)?,
            }
        }
        ActuationRecord::DpniBound { dpni } => ModelAction::KernelBind {
            obj: obj(ObjectRef::new(Family::Dpni, dpni.into_inner())),
        },
        ActuationRecord::DprcBound { .. } => {
            return Err("the journal does not record whether the bind was vfio or kernel".into());
        }
    })
}

fn obj(o: ObjectRef) -> ObjRef {
    ObjRef {
        fam: o.family(),
        num: o.ordinal(),
    }
}

fn dprc(d: DprcId) -> ObjRef {
    obj(ObjectRef::new(Family::Dprc, d.into_inner()))
}

/// The model connects at the root only; another ancestor is an operand it cannot express.
fn root_ancestor(ancestor: DprcId) -> Result<(), String> {
    if ancestor == DprcId::ROOT {
        Ok(())
    } else {
        Err(format!("the edge was issued at {ancestor}, not the root"))
    }
}

/// A journaled peer carries no port, so only a single-port peer lifts to an endpoint.
fn single_port(peer: ObjectRef) -> Result<EndpointRef, String> {
    if matches!(peer.family(), Family::Dpsw | Family::Dpdmux) {
        return Err(format!(
            "the journal does not record the port on peer {peer}"
        ));
    }
    Ok(EndpointRef {
        obj: obj(peer),
        port: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn journal(records: &[ActuationRecord]) -> RunJournal {
        let mut j = RunJournal::new();
        for r in records {
            j.append(*r, Vec::new());
        }
        j
    }

    #[test]
    fn a_switch_port_edge_lifts_with_its_interface() {
        let dpsw = ObjectRef::new(Family::Dpsw, 2);
        let peer = ObjectRef::new(Family::Dpmac, 5);
        let steps = lift(&journal(&[ActuationRecord::SwitchPortConnected {
            ancestor: DprcId::ROOT,
            dpsw,
            ifx: 3,
            peer,
        }]))
        .unwrap();
        assert_eq!(
            steps[0].action,
            ModelAction::ConnectEdge {
                a: EndpointRef {
                    obj: obj(dpsw),
                    port: 3
                },
                b: EndpointRef {
                    obj: obj(peer),
                    port: 0
                },
            }
        );
        assert_eq!(steps[0].verbs[0].0, "dprc connect");
    }

    #[test]
    fn an_under_determined_entry_stops_the_lift_at_its_index() {
        let dpni = dpaa2_api::core::model::DpniId::new(4);
        let records = [
            ActuationRecord::DpniBound { dpni },
            ActuationRecord::Connected {
                ancestor: DprcId::ROOT,
                dpni,
                peer: ObjectRef::new(Family::Dpsw, 1),
            },
            ActuationRecord::DprcCreated {
                dprc: DprcId::new(2),
            },
        ];
        let err = lift(&journal(&records)).unwrap_err();
        assert_eq!((err.index, err.record), (1, records[1]));
        assert_eq!(lift(&journal(&records[2..])).unwrap_err().index, 0);
    }
}
