//! Whitelist sweep: every constructible command word resolves to an accepted
//! row of the kernel whitelist (mc-portal-backend design D1, ADR-0021), read
//! from the interface-descriptor IR export (ADR-0026).
//!
//! Each family is enumerated from the list `family_verbs!` declares with its
//! verb types (mc-portal-backend design D12), so no verb exists unswept.
//! Operands never change the command word, so one word per verb suffices;
//! that includes the counter and statistics-page payloads.

use crate::core::firmware::Asserted;
use crate::core::frame::{CommandId, Frame, ResponseFrame, STATUS_OK};
use crate::core::handle::{COMMAND_ID_CLOSE, Carrier, Family, SESSION_REQUIRES};
use crate::core::portal::TransportRefusal;
use crate::core::verb::{Capabilities, encoded};
use crate::{
    CommandName, Dpaiop, Dpbp, Dpci, Dpcon, Dpdcei, Dpdmai, Dpdmux, Dpio, Dpmac, Dpmcp, Dpni, Dprc,
    Dprtc, Dpseci, Dpsw,
};

/// The kernel whitelist, exported by the interface-descriptor IR (ADR-0026).
const WHITELIST_JSON: &str = include_str!("../../../../data/dpaa2/lx2160a/gen/lx2160a.json");

/// One whitelist row: name, value, mask, and the `CHECK_MODULE_ID` and `CAP_NET_ADMIN` flags.
struct Row {
    name: CommandName,
    value: u16,
    mask: u16,
    check_module_id: bool,
    cap_net_admin: bool,
}

/// Read the exported whitelist rows in kernel order.
fn whitelist() -> Vec<Row> {
    let ir: serde_json::Value = serde_json::from_str(WHITELIST_JSON).unwrap();
    let word =
        |row: &serde_json::Value, key: &str| u16::try_from(row[key].as_u64().unwrap()).unwrap();
    ir["whitelist"]
        .as_array()
        .expect("the IR exports a whitelist")
        .iter()
        .map(|row| Row {
            name: CommandName::from(row["name"].as_str().unwrap()),
            value: word(row, "value"),
            mask: word(row, "mask"),
            check_module_id: row["check_module_id"].as_bool().unwrap(),
            cap_net_admin: row["cap_net_admin"].as_bool().unwrap(),
        })
        .collect()
}

/// The kernel rule (`fsl_mc_command_check`): the first matching row wins; a
/// `CHECK_MODULE_ID` row also needs the module field in `1..=0x10`.
fn resolve(rows: &[Row], word: u16) -> Option<&Row> {
    rows.iter().find(|row| {
        word & row.mask == row.value
            && (!row.check_module_id || (1..=0x10).contains(&((word >> 4) & 0x3f)))
    })
}

/// Records every sent frame and answers each one OK with zero params.
#[derive(Default)]
struct Recorder {
    sent: Vec<Frame>,
}

impl Carrier for Recorder {
    fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        self.sent.push(frame);
        Ok(ResponseFrame::new(STATUS_OK, 0))
    }
}

/// The word each token-0 query sends, read off the real send path.
fn sent_word(send: impl FnOnce(&mut Recorder)) -> CommandId {
    let mut recorder = Recorder::default();
    send(&mut recorder);
    recorder.sent[0].command_id()
}

/// Every family's declared verbs.
type FamilyVerbs = (
    &'static str,
    &'static [(
        &'static str,
        CommandId,
        Capabilities,
        &'static str,
        &'static str,
    )],
);
pub(super) const FAMILY_VERBS: [FamilyVerbs; 15] = [
    ("dprc", super::dprc::VERBS),
    ("dpmac", super::dpmac::VERBS),
    ("dpbp", super::dpbp::VERBS),
    ("dpio", super::dpio::VERBS),
    ("dpcon", super::dpcon::VERBS),
    ("dpmcp", super::dpmcp::VERBS),
    ("dpni", super::dpni::VERBS),
    ("dpsw", super::dpsw::VERBS),
    ("dpdmux", super::dpdmux::VERBS),
    ("dpseci", super::dpseci::VERBS),
    ("dpaiop", super::dpaiop::VERBS),
    ("dpci", super::dpci::VERBS),
    ("dpdcei", super::dpdcei::VERBS),
    ("dpdmai", super::dpdmai::VERBS),
    ("dprtc", super::dprtc::VERBS),
];

/// Every constructible command word, labelled for the failure message.
pub(super) fn every_word() -> Vec<(String, CommandId)> {
    let mut words: Vec<(String, CommandId)> = Vec::new();
    for (family, verbs) in FAMILY_VERBS {
        words.extend(
            verbs
                .iter()
                .map(|(verb, id, ..)| (format!("{family} {verb}"), *id)),
        );
    }
    words.extend([
        ("OPEN dpaiop".to_owned(), Dpaiop::OPEN),
        ("OPEN dpbp".to_owned(), Dpbp::OPEN),
        ("OPEN dpci".to_owned(), Dpci::OPEN),
        ("OPEN dpcon".to_owned(), Dpcon::OPEN),
        ("OPEN dpdcei".to_owned(), Dpdcei::OPEN),
        ("OPEN dpdmai".to_owned(), Dpdmai::OPEN),
        ("OPEN dpdmux".to_owned(), Dpdmux::OPEN),
        ("OPEN dpio".to_owned(), Dpio::OPEN),
        ("OPEN dpmac".to_owned(), Dpmac::OPEN),
        ("OPEN dpmcp".to_owned(), Dpmcp::OPEN),
        ("OPEN dpni".to_owned(), Dpni::OPEN),
        ("OPEN dprc".to_owned(), Dprc::OPEN),
        ("OPEN dprtc".to_owned(), Dprtc::OPEN),
        ("OPEN dpseci".to_owned(), Dpseci::OPEN),
        ("OPEN dpsw".to_owned(), Dpsw::OPEN),
        ("CLOSE".to_owned(), COMMAND_ID_CLOSE),
    ]);
    let word = sent_word(|r| {
        let _ = Dpaiop::api_version(r);
    });
    words.push(("GET_API_VERSION dpaiop".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dpbp::api_version(r);
    });
    words.push(("GET_API_VERSION dpbp".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dpci::api_version(r);
    });
    words.push(("GET_API_VERSION dpci".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dpcon::api_version(r);
    });
    words.push(("GET_API_VERSION dpcon".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dpdcei::api_version(r);
    });
    words.push(("GET_API_VERSION dpdcei".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dpdmai::api_version(r);
    });
    words.push(("GET_API_VERSION dpdmai".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dpdmux::api_version(r);
    });
    words.push(("GET_API_VERSION dpdmux".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dpio::api_version(r);
    });
    words.push(("GET_API_VERSION dpio".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dpmac::api_version(r);
    });
    words.push(("GET_API_VERSION dpmac".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dpmcp::api_version(r);
    });
    words.push(("GET_API_VERSION dpmcp".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dpni::api_version(r);
    });
    words.push(("GET_API_VERSION dpni".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dprtc::api_version(r);
    });
    words.push(("GET_API_VERSION dprtc".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dpseci::api_version(r);
    });
    words.push(("GET_API_VERSION dpseci".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dpsw::api_version(r);
    });
    words.push(("GET_API_VERSION dpsw".to_owned(), word));
    let firmware = sent_word(|r| {
        let _ = Asserted::new(r);
    });
    words.push(("DPMNG GET_VERSION".to_owned(), firmware));
    words
}

/// Lets [`Asserted::new`] borrow the recorder.
impl Carrier for &mut Recorder {
    fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        (**self).carry(frame)
    }
}

#[test]
fn every_constructible_command_resolves_to_an_accepted_row() {
    let rows = whitelist();
    assert!(
        rows.len() > 40,
        "IR whitelist export carried {} rows",
        rows.len()
    );
    let unresolved: Vec<String> = every_word()
        .into_iter()
        .filter(|(_, id)| resolve(&rows, id.raw()).is_none())
        .map(|(label, id)| format!("{label} = {:#06x}", id.raw()))
        .collect();
    assert!(unresolved.is_empty(), "no accepted row: {unresolved:#?}");
    // Negative control: the refused `DPMAC_CMDID_SET_LINK_STATE` (policy table §3) resolves nowhere.
    assert!(resolve(&rows, 0x0c32).is_none());
}

#[test]
fn every_verb_requires_what_its_row_states() {
    let rows = whitelist();
    let mut checked: Vec<(String, CommandId, Capabilities)> = Vec::new();
    for (family, verbs) in FAMILY_VERBS {
        checked.extend(
            verbs
                .iter()
                .map(|(verb, id, requires, ..)| (format!("{family} {verb}"), *id, *requires)),
        );
    }
    checked.extend(
        every_word()
            .into_iter()
            .filter(|(row_name, _)| row_name.starts_with("OPEN ") || row_name == "CLOSE")
            .map(|(row_name, id)| (row_name, id, SESSION_REQUIRES)),
    );
    let red: Vec<String> = checked
        .iter()
        .filter(|(_, id, requires)| {
            let row = resolve(&rows, id.raw()).expect("swept to an accepted row");
            *requires
                != if row.cap_net_admin {
                    Capabilities::NET_ADMIN
                } else {
                    Capabilities::NONE
                }
        })
        .map(|(label, id, requires)| format!("{label} = {:#06x}: declares {requires:?}", id.raw()))
        .collect();
    assert!(red.is_empty(), "capability drift: {red:#?}");
    assert_eq!(checked.len(), 77 + 16);
}

#[test]
fn the_sweep_covers_every_variant() {
    let counts = [
        super::dprc::VERBS.len(),
        super::dpmac::VERBS.len(),
        super::dpni::VERBS.len(),
        super::dpsw::VERBS.len(),
        super::dpdmux::VERBS.len(),
        super::dpbp::VERBS.len(),
        super::dpcon::VERBS.len(),
        super::dpio::VERBS.len(),
        super::dpmcp::VERBS.len(),
        super::dpseci::VERBS.len(),
        super::dpaiop::VERBS.len(),
        super::dpci::VERBS.len(),
        super::dpdcei::VERBS.len(),
        super::dpdmai::VERBS.len(),
        super::dprtc::VERBS.len(),
    ];
    assert_eq!(counts, [46, 3, 6, 4, 3, 1, 1, 1, 1, 2, 3, 3, 1, 1, 1]);
    assert_eq!(every_word().len(), 77 + 16 + 14 + 1);
}

// The kernel whitelist names 0x0a8 GET and 0x0a9 SET, the reverse of
// restool's `DPSW_CMDID_IF_SET_TAILDROP` 0x0A8 / `DPSW_CMDID_IF_GET_TAILDROP`
// 0x0A9 (fsl_dpsw_cmd.h), so the dpsw taildrop read crosses under the row
// named `DPSW_SET_TAILDROP`, which also gates it on `CAP_NET_ADMIN`.
#[test]
fn the_dpsw_taildrop_read_crosses_under_the_row_named_set_taildrop() {
    let word = encoded(&super::dpsw::IfGetTaildrop(0), 0)
        .command_id()
        .raw();
    assert_eq!(word, 0x0a91);
    let rows = whitelist();
    let row = resolve(&rows, word).map(|row| row.name.as_str());
    assert_eq!(row, Some("DPSW_SET_TAILDROP"));
}
