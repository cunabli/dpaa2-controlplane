//! The acts a run recorded, as rows: what it changed, what it undid and what it leaves
//! (nested-cli task 3.3).

use dpaa2_api::contract::{ActObject, ActVerb, AttemptedAct};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::plan::rollback::{ActuationRecord, Residue};
use dpaa2_api::plan::rollback_exec::FailureDisposition;

use super::Value;
use super::cell::{Action, ContainerName, Maybe, ObjectName, RemainingState};

crate::report::report! {
    /// One act of the run, on an object the board holds.
    record Act {
        /// What the act did.
        action: Action,
        /// The object it acted on, by board id.
        object: ObjectName,
        /// The other end of a connect.
        peer: Maybe<ObjectName>,
        /// The container it acted in, when the record names one.
        r#in: Maybe<ContainerName>,
    }
    /// One act a failed run leaves on the board, and why it is still there.
    record Remaining {
        /// Why the act is still on the board.
        state: RemainingState,
        /// What the act did.
        action: Action,
        /// The object it acted on, by board id.
        object: ObjectName,
        /// The other end of a connect.
        peer: Maybe<ObjectName>,
        /// The container it acted in, when the record names one.
        r#in: Maybe<ContainerName>,
    }
}

/// What a run that stopped while acting undid, and what it leaves.
#[derive(serde::Serialize, Debug, Default)]
pub struct Unwind {
    /// The acts undone, in the order they were undone.
    pub undone: Vec<Act>,
    /// The acts still on the board.
    pub remains: Vec<Remaining>,
}

impl Unwind {
    /// What the failure policy did: a rollback's undone acts and what it could not undo, or
    /// under abort every act left standing. `root` is the container the run started in.
    #[must_use]
    pub fn of(disposition: &FailureDisposition, root: &str) -> Self {
        match disposition {
            FailureDisposition::RolledBack(report) => Self {
                undone: report
                    .unwound
                    .iter()
                    .map(|record| act(record, root))
                    .collect(),
                remains: report
                    .residue
                    .iter()
                    .map(|residue| residue_row(residue, root))
                    .chain(
                        report
                            .unreversed
                            .iter()
                            .map(|record| remaining(RemainingState::NotReversed, record, root)),
                    )
                    .collect(),
            },
            FailureDisposition::Aborted { prefix } => Self::standing(prefix, root),
        }
    }

    /// Nothing undone: every recorded act stands.
    #[must_use]
    pub fn standing(records: &[ActuationRecord], root: &str) -> Self {
        Self {
            undone: Vec::new(),
            remains: records
                .iter()
                .map(|record| remaining(RemainingState::Standing, record, root))
                .collect(),
        }
    }

    /// Appends the two sections at depth zero.
    pub fn write(&self, color: bool, out: &mut String) {
        self.undone.show("undone", 0, color, out);
        self.remains.show("remains", 0, color, out);
    }
}

fn board_object(object: ObjectRef) -> ObjectName {
    ObjectName::existing(object.family(), object)
}

fn container(id: Option<DprcId>, root: &str) -> Maybe<ContainerName> {
    Maybe(Some(ContainerName {
        id: Some(id.map_or_else(|| root.to_owned(), |id| id.to_string())),
        label: None,
    }))
}

/// One recorded act as a row. A record that names no container, a container create or a
/// driver bind, leaves IN empty.
#[must_use]
pub fn act(record: &ActuationRecord, root: &str) -> Act {
    let (action, object, peer, place) = match *record {
        ActuationRecord::DpniCreated {
            dpni,
            container: home,
        } => (
            Action::Create,
            ObjectName::existing(Family::Dpni, dpni),
            None,
            container(home, root),
        ),
        ActuationRecord::DprcCreated { dprc } => (
            Action::Create,
            ObjectName::existing(Family::Dprc, dprc),
            None,
            Maybe(None),
        ),
        ActuationRecord::PoolObjectCreated {
            object,
            container: home,
        }
        | ActuationRecord::DpseciCreated {
            object,
            container: home,
        }
        | ActuationRecord::DpswCreated {
            object,
            container: home,
        }
        | ActuationRecord::DpdmuxCreated {
            object,
            container: home,
        } => (
            Action::Create,
            board_object(object),
            None,
            container(home, root),
        ),
        ActuationRecord::Connected {
            ancestor,
            dpni,
            peer,
        } => (
            Action::Connect,
            ObjectName::existing(Family::Dpni, dpni),
            Some(board_object(peer)),
            container(Some(ancestor), root),
        ),
        ActuationRecord::SwitchPortConnected {
            ancestor,
            dpsw,
            ifx,
            peer,
        } => (
            Action::Connect,
            board_object(dpsw).with_interface(ifx),
            Some(board_object(peer)),
            container(Some(ancestor), root),
        ),
        ActuationRecord::DpniBound { dpni } => (
            Action::Bind,
            ObjectName::existing(Family::Dpni, dpni),
            None,
            Maybe(None),
        ),
        ActuationRecord::DprcBound { dprc } => (
            Action::Bind,
            ObjectName::existing(Family::Dprc, dprc),
            None,
            Maybe(None),
        ),
    };
    Act {
        action,
        object,
        peer: Maybe(peer),
        r#in: place,
    }
}

/// The act a verb was attempting when it failed, as a row. A verb that names no container
/// leaves IN as its recorded twin does: a create or a connect is in `root`, other verbs and a
/// container create name none.
#[must_use]
pub fn attempted(act: &AttemptedAct, root: &str) -> Act {
    let action = match act.verb {
        ActVerb::Create => Action::Create,
        ActVerb::Destroy => Action::Destroy,
        ActVerb::Connect => Action::Connect,
        ActVerb::Disconnect => Action::Disconnect,
        ActVerb::Assign => Action::Assign,
        ActVerb::Unassign => Action::Unassign,
        ActVerb::Config => Action::Config,
        ActVerb::Bind => Action::Bind,
        ActVerb::Unbind => Action::Unbind,
    };
    let object = match &act.object {
        ActObject::Existing(object) => board_object(*object),
        ActObject::New { family, label } => ObjectName::planned(*family, label.clone()),
        // A create that stopped after it landed still names the create it attempted.
        ActObject::Created(stopped) => {
            ObjectName::planned(stopped.object.family(), stopped.label.clone())
        }
    };
    let container_create = matches!(
        act.object,
        ActObject::New {
            family: Family::Dprc,
            ..
        }
    );
    let place = match (act.container, act.verb) {
        (Some(id), _) => container(Some(id), root),
        (None, ActVerb::Create) if !container_create => container(None, root),
        (None, ActVerb::Connect) => container(None, root),
        (None, _) => Maybe(None),
    };
    Act {
        action,
        object,
        peer: Maybe(act.peer.map(board_object)),
        r#in: place,
    }
}

fn remaining(state: RemainingState, record: &ActuationRecord, root: &str) -> Remaining {
    let Act {
        action,
        object,
        peer,
        r#in,
    } = act(record, root);
    Remaining {
        state,
        action,
        object,
        peer,
        r#in,
    }
}

/// A root object a rollback cannot reclaim: the run created it, and a reboot clears it.
fn residue_row(residue: &Residue, root: &str) -> Remaining {
    let (Residue::RootPopulation { object } | Residue::DpioSeat { object }) = *residue;
    Remaining {
        state: RemainingState::CleanOnReboot,
        action: Action::Create,
        object: board_object(object),
        peer: Maybe(None),
        r#in: container(None, root),
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::model::{DpniId, DprcId, ObjectRef};
    use dpaa2_api::plan::rollback::{ActuationRecord, Residue};
    use dpaa2_api::plan::rollback_exec::{FailureDisposition, RollbackReport};

    use dpaa2_api::contract::{ActObject, ActVerb, AttemptedAct};

    use super::{Unwind, act, attempted};
    use crate::report::table;

    fn cells(record: &ActuationRecord) -> Vec<String> {
        table::cells(&act(record, "dprc.1"))
    }

    #[test]
    fn each_record_is_one_row_by_board_id() {
        let created = ActuationRecord::DpniCreated {
            dpni: DpniId::new(3),
            container: None,
        };
        assert_eq!(cells(&created), ["create", "dpni.3", "-", "dprc.1"]);
        let switch = ActuationRecord::SwitchPortConnected {
            ancestor: FakeBackend::DEFAULT_ROOT,
            dpsw: ObjectRef::new(Family::Dpsw, 9),
            ifx: 2,
            peer: ObjectRef::new(Family::Dpni, 4),
        };
        assert_eq!(cells(&switch), ["connect", "dpsw.9.2", "dpni.4", "dprc.1"]);
        let bound = ActuationRecord::DprcBound {
            dprc: DprcId::new(2),
        };
        assert_eq!(cells(&bound), ["bind", "dprc.2", "-", "-"]);
    }

    #[test]
    fn a_failed_act_is_one_row_by_board_id_or_by_label() {
        let assign = AttemptedAct {
            verb: ActVerb::Assign,
            object: ActObject::Existing(ObjectRef::new(Family::Dpbp, 7)),
            peer: None,
            container: Some(DprcId::new(2)),
        };
        assert_eq!(
            table::cells(&attempted(&assign, "dprc.1")),
            ["assign", "dpbp.7", "-", "dprc.2"]
        );
        let create = AttemptedAct {
            verb: ActVerb::Create,
            object: ActObject::New {
                family: Family::Dpbp,
                label: "pool".into(),
            },
            peer: None,
            container: None,
        };
        assert_eq!(
            table::cells(&attempted(&create, "dprc.1")),
            ["create", "dpbp/pool", "-", "dprc.1"]
        );
    }

    #[test]
    fn a_rollback_lists_undone_then_what_remains() {
        let created = ActuationRecord::DpniCreated {
            dpni: DpniId::new(7),
            container: Some(DprcId::new(2)),
        };
        let report = RollbackReport {
            unwound: vec![created],
            residue: vec![Residue::DpioSeat {
                object: ObjectRef::new(Family::Dpio, 12),
            }],
            unreversed: vec![ActuationRecord::DpniBound {
                dpni: DpniId::new(7),
            }],
        };
        let unwind = Unwind::of(&FailureDisposition::RolledBack(report), "dprc.1");
        let mut out = String::new();
        unwind.write(false, &mut out);
        assert_eq!(
            out,
            "undone: 1\n\
            \x20 ACTION  OBJECT  PEER  IN\n\
            \x20 create  dpni.7  -     dprc.2\n\
             remains: 2\n\
            \x20 STATE            ACTION  OBJECT   PEER  IN\n\
            \x20 clean-on-reboot  create  dpio.12  -     dprc.1\n\
            \x20 not-reversed     bind    dpni.7   -     -\n"
        );
        let aborted = Unwind::of(
            &FailureDisposition::Aborted {
                prefix: vec![created],
            },
            "dprc.1",
        );
        assert!(aborted.undone.is_empty());
        let mut out = String::new();
        aborted.write(false, &mut out);
        assert!(out.starts_with("undone: none\nremains: 1\n"), "{out}");
        assert!(out.contains("standing  create  dpni.7"), "{out}");
    }
}
