//! Whitelist sweep: every constructible command word resolves to an accepted
//! row of `docs/baseline/mc-ioctl-policy.md` (mc-portal-backend design D1, ADR-0021).
//!
//! Each family sum is enumerated by a successor chain: a `match` with one arm
//! per variant that names the next variant's representative, so a new variant
//! does not compile until it joins the chain. Operands never change the
//! command word, so one representative per variant suffices; that includes
//! the counter and statistics-page payloads.

use std::collections::HashSet;
use std::mem::discriminant;

use crate::core::firmware::Asserted;
use crate::core::frame::{CommandId, Frame, ResponseFrame, STATUS_OK};
use crate::core::handle::{COMMAND_ID_CLOSE, Carrier, Family, FamilyCommand};
use crate::core::portal::{DpseciRead, Token, TransportRefusal};
use crate::{
    CommandName, Dpbp, DpbpCommand, Dpcon, DpconCommand, Dpdmux, DpdmuxCommand, DpdmuxCounter,
    DpdmuxCreate, DpdmuxMethod, Dpio, DpioChannelMode, DpioCommand, DpioCreate, Dpmac,
    DpmacCommand, DpmacCounter, Dpmcp, DpmcpCommand, Dpni, DpniCommand, DpniCreate, Dprc,
    DprcCommand, Dpseci, DpseciCommand, DpseciCreate, Dpsw, DpswBroadcast, DpswCommand,
    DpswCounter, DpswCreate, DpswFlooding, Endpoint, Label, ObjectType, ResourceType,
};

/// The policy table the kernel whitelist is read from.
const POLICY_MD: &str = include_str!("../../../../docs/baseline/mc-ioctl-policy.md");

/// One `§1` whitelist row: name, value, mask, and the `CHECK_MODULE_ID` flag.
struct Row {
    name: CommandName,
    value: u16,
    mask: u16,
    check_module_id: bool,
}

/// Parse `§1` of the policy table; a data row starts with its numeric index.
fn whitelist() -> Vec<Row> {
    let section = POLICY_MD
        .split("## 1.")
        .nth(1)
        .and_then(|rest| rest.split("## 2").next())
        .expect("the policy table has a section 1");
    let hex = |cell: &str| u16::from_str_radix(cell.trim_start_matches("0x"), 16).unwrap();
    section
        .lines()
        .filter_map(|line| {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            (cells.len() >= 8 && cells[1].parse::<u32>().is_ok()).then(|| Row {
                name: CommandName::from(cells[2]),
                value: hex(cells[3]),
                mask: hex(cells[4]),
                check_module_id: cells[7].contains("CHECK_MODULE_ID"),
            })
        })
        .collect()
}

/// The kernel rule (`fsl_mc_command_check`): the first matching row wins; a
/// `CHECK_MODULE_ID` row also needs the module field in `1..=0x10`.
fn resolve(rows: &[Row], word: u16) -> Option<&str> {
    rows.iter()
        .find(|row| {
            word & row.mask == row.value
                && (!row.check_module_id || (1..=0x10).contains(&((word >> 4) & 0x3f)))
        })
        .map(|row| row.name.as_str())
}

/// Walk a successor chain from `first`, refusing a repeated variant.
fn chain<C: Copy>(first: C, next: impl Fn(C) -> Option<C>) -> Vec<C> {
    let mut seen = HashSet::new();
    let mut all = Vec::new();
    let mut at = Some(first);
    while let Some(command) = at {
        assert!(
            seen.insert(discriminant(&command)),
            "the chain revisits a variant"
        );
        all.push(command);
        at = next(command);
    }
    all
}

fn endpoint() -> Endpoint {
    Endpoint {
        object: ObjectType::Dpni,
        id: 0,
        interface: 0,
    }
}

#[allow(clippy::too_many_lines)] // one arm per dprc variant
fn dprc() -> Vec<DprcCommand> {
    use DprcCommand as C;
    let label = Label::try_from("x").unwrap();
    chain(C::GetAttributes, |command| match command {
        C::GetAttributes => Some(C::GetObjCount),
        C::GetObjCount => Some(C::GetObj { index: 0 }),
        C::GetObj { .. } => Some(C::GetPoolCount),
        C::GetPoolCount => Some(C::GetPool { index: 0 }),
        C::GetPool { .. } => Some(C::GetResCount(ResourceType::try_from("bp").unwrap())),
        C::GetResCount(_) => Some(C::GetConnection(endpoint())),
        C::GetConnection(_) => Some(C::Assign {
            container: 0,
            object: ObjectType::Dpni,
            id: 0,
            plugged: false,
        }),
        C::Assign { .. } => Some(C::Unassign {
            container: 0,
            object: ObjectType::Dpni,
            id: 0,
        }),
        C::Unassign { .. } => Some(C::SetObjLabel {
            object: ObjectType::Dpni,
            id: 0,
            label,
        }),
        C::SetObjLabel { .. } => Some(C::Connect(endpoint(), endpoint())),
        C::Connect(..) => Some(C::Disconnect(endpoint())),
        C::Disconnect(_) => Some(C::CreateContainer { options: 0, label }),
        C::CreateContainer { .. } => Some(C::DestroyContainer { id: 0 }),
        C::DestroyContainer { .. } => Some(C::CreateDpbp),
        C::CreateDpbp => Some(C::DestroyDpbp(0)),
        C::DestroyDpbp(_) => Some(C::CreateDpcon { num_priorities: 0 }),
        C::CreateDpcon { .. } => Some(C::DestroyDpcon(0)),
        C::DestroyDpcon(_) => Some(C::CreateDpmcp),
        C::CreateDpmcp => Some(C::DestroyDpmcp(0)),
        C::DestroyDpmcp(_) => Some(C::CreateDpio(DpioCreate {
            channel_mode: DpioChannelMode::NoChannel,
            num_priorities: 0,
        })),
        C::CreateDpio(_) => Some(C::DestroyDpio(0)),
        C::DestroyDpio(_) => Some(C::CreateDpni(DpniCreate {
            options: 0,
            num_queues: 0,
            num_tcs: 0,
            num_ceetm_ch: 0,
            vlan_filter_entries: 0,
            qos_entries: 0,
            fs_entries: 0,
            num_cgs: 0,
        })),
        C::CreateDpni(_) => Some(C::DestroyDpni(0)),
        C::DestroyDpni(_) => Some(C::CreateDpsw(DpswCreate {
            num_ifs: 0,
            max_fdbs: 0,
            flooding: DpswFlooding::PerVlan,
            broadcast: DpswBroadcast::PerObject,
            max_vlans: 0,
            max_fdb_entries: 0,
            fdb_aging_time: 0,
            max_fdb_mc_groups: 0,
        })),
        C::CreateDpsw(_) => Some(C::DestroyDpsw(0)),
        C::DestroyDpsw(_) => Some(C::CreateDpdmux(DpdmuxCreate {
            method: DpdmuxMethod::None,
            num_ifs: 0,
            max_dmat_entries: 0,
            max_mc_groups: 0,
            options: 0,
        })),
        C::CreateDpdmux(_) => Some(C::DestroyDpdmux(0)),
        C::DestroyDpdmux(_) => Some(C::CreateDpseci(DpseciCreate {
            priorities: [0; 8],
            num_tx_queues: 0,
            num_rx_queues: 0,
        })),
        C::CreateDpseci(_) => Some(C::DestroyDpseci(0)),
        C::DestroyDpseci(_) => None,
    })
}

fn dpmac() -> Vec<DpmacCommand> {
    use DpmacCommand as C;
    chain(C::GetAttributes, |command| match command {
        C::GetAttributes => Some(C::GetMacAddr),
        C::GetMacAddr => Some(C::GetCounter(DpmacCounter::IngFrame64)),
        C::GetCounter(_) => None,
    })
}

fn dpni() -> Vec<DpniCommand> {
    use DpniCommand as C;
    chain(C::GetAttributes, |command| match command {
        C::GetAttributes => Some(C::GetLinkState),
        C::GetLinkState => Some(C::GetPrimaryMac),
        C::GetPrimaryMac => Some(C::GetMaxFrameLength),
        C::GetMaxFrameLength => Some(C::GetStatistics { page: 0, param: 0 }),
        C::GetStatistics { .. } => Some(C::SetPrimaryMac { mac: [0; 6] }),
        C::SetPrimaryMac { .. } => None,
    })
}

fn dpsw() -> Vec<DpswCommand> {
    use DpswCommand as C;
    chain(C::GetAttributes, |command| match command {
        C::GetAttributes => Some(C::IfGetCounter {
            interface: 0,
            counter: DpswCounter::IngFrame,
        }),
        C::IfGetCounter { .. } => Some(C::IfGetTaildrop { interface: 0 }),
        C::IfGetTaildrop { .. } => Some(C::IfGetMaxFrameLength { interface: 0 }),
        C::IfGetMaxFrameLength { .. } => None,
    })
}

fn dpdmux() -> Vec<DpdmuxCommand> {
    use DpdmuxCommand as C;
    chain(C::GetAttributes, |command| match command {
        C::GetAttributes => Some(C::IfGetCounter {
            interface: 0,
            counter: DpdmuxCounter::IngFrame,
        }),
        C::IfGetCounter { .. } => Some(C::GetMaxFrameLength { interface: 0 }),
        C::GetMaxFrameLength { .. } => None,
    })
}

fn dpbp() -> Vec<DpbpCommand> {
    chain(DpbpCommand::GetAttributes, |command| match command {
        DpbpCommand::GetAttributes => None,
    })
}

fn dpcon() -> Vec<DpconCommand> {
    chain(DpconCommand::GetAttributes, |command| match command {
        DpconCommand::GetAttributes => None,
    })
}

fn dpio() -> Vec<DpioCommand> {
    chain(DpioCommand::GetAttributes, |command| match command {
        DpioCommand::GetAttributes => None,
    })
}

fn dpmcp() -> Vec<DpmcpCommand> {
    chain(DpmcpCommand::GetAttributes, |command| match command {
        DpmcpCommand::GetAttributes => None,
    })
}

fn dpseci() -> Vec<DpseciCommand> {
    use DpseciCommand as C;
    chain(C::GetAttributes, |command| match command {
        C::GetAttributes => Some(C::GetTxQueue { queue: 0 }),
        C::GetTxQueue { .. } => None,
    })
}

fn dpseci_read() -> Vec<DpseciRead> {
    use DpseciRead as C;
    let token = Token(0);
    chain(C::Open { dpseci_id: 0 }, |command| match command {
        C::Open { .. } => Some(C::GetAttributes { token }),
        C::GetAttributes { .. } => Some(C::GetApiVersion),
        C::GetApiVersion => Some(C::GetTxQueue { token, queue: 0 }),
        C::GetTxQueue { .. } => Some(C::Close { token }),
        C::Close { .. } => None,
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

/// Every constructible command word, labelled for the failure message.
fn every_word() -> Vec<(String, CommandId)> {
    fn sum<C: FamilyCommand + Copy + std::fmt::Debug>(
        family: &str,
        all: Vec<C>,
    ) -> Vec<(String, CommandId)> {
        all.into_iter()
            .map(move |command| {
                (
                    format!("{family} {command:?}"),
                    command.encode().command_id(),
                )
            })
            .collect()
    }
    let mut words: Vec<(String, CommandId)> = Vec::new();
    words.extend(sum("dprc", dprc()));
    words.extend(sum("dpmac", dpmac()));
    words.extend(sum("dpni", dpni()));
    words.extend(sum("dpsw", dpsw()));
    words.extend(sum("dpdmux", dpdmux()));
    words.extend(sum("dpbp", dpbp()));
    words.extend(sum("dpcon", dpcon()));
    words.extend(sum("dpio", dpio()));
    words.extend(sum("dpmcp", dpmcp()));
    words.extend(sum("dpseci", dpseci()));
    words.extend(
        dpseci_read()
            .into_iter()
            .map(|command| (format!("legacy {command:?}"), command.encode().command_id())),
    );
    words.extend([
        ("OPEN dpbp".to_owned(), Dpbp::OPEN),
        ("OPEN dpcon".to_owned(), Dpcon::OPEN),
        ("OPEN dpdmux".to_owned(), Dpdmux::OPEN),
        ("OPEN dpio".to_owned(), Dpio::OPEN),
        ("OPEN dpmac".to_owned(), Dpmac::OPEN),
        ("OPEN dpmcp".to_owned(), Dpmcp::OPEN),
        ("OPEN dpni".to_owned(), Dpni::OPEN),
        ("OPEN dprc".to_owned(), Dprc::OPEN),
        ("OPEN dpseci".to_owned(), Dpseci::OPEN),
        ("OPEN dpsw".to_owned(), Dpsw::OPEN),
        ("CLOSE".to_owned(), COMMAND_ID_CLOSE),
    ]);
    let word = sent_word(|r| {
        let _ = Dpbp::api_version(r);
    });
    words.push(("GET_API_VERSION dpbp".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dpdmux::api_version(r);
    });
    words.push(("GET_API_VERSION dpdmux".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dpmac::api_version(r);
    });
    words.push(("GET_API_VERSION dpmac".to_owned(), word));
    let word = sent_word(|r| {
        let _ = Dpni::api_version(r);
    });
    words.push(("GET_API_VERSION dpni".to_owned(), word));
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
    assert!(rows.len() > 40, "section 1 parsed {} rows", rows.len());
    let unresolved: Vec<String> = every_word()
        .into_iter()
        .filter(|(_, id)| resolve(&rows, id.raw()).is_none())
        .map(|(label, id)| format!("{label} = {:#06x}", id.raw()))
        .collect();
    assert!(unresolved.is_empty(), "no accepted row: {unresolved:#?}");
    // Negative control: the refused `DPMAC_CMDID_SET_LINK_STATE` (policy table §3) resolves nowhere.
    assert_eq!(resolve(&rows, 0x0c32), None);
}

#[test]
fn the_sweep_covers_every_variant() {
    let counts = [
        dprc().len(),
        dpmac().len(),
        dpni().len(),
        dpsw().len(),
        dpdmux().len(),
        dpbp().len(),
        dpcon().len(),
        dpio().len(),
        dpmcp().len(),
        dpseci().len(),
        dpseci_read().len(),
    ];
    assert_eq!(counts, [30, 3, 6, 4, 3, 1, 1, 1, 1, 2, 5]);
    assert_eq!(every_word().len(), 57 + 11 + 6 + 1);
}

// The kernel whitelist names 0x0a8 GET and 0x0a9 SET, the reverse of
// restool's `DPSW_CMDID_IF_SET_TAILDROP` 0x0A8 / `DPSW_CMDID_IF_GET_TAILDROP`
// 0x0A9 (fsl_dpsw_cmd.h), so the dpsw taildrop read crosses under the row
// named `DPSW_SET_TAILDROP`, which also gates it on `CAP_NET_ADMIN`.
#[test]
fn the_dpsw_taildrop_read_crosses_under_the_row_named_set_taildrop() {
    let word = DpswCommand::IfGetTaildrop { interface: 0 }
        .encode()
        .command_id()
        .raw();
    assert_eq!(word, 0x0a91);
    assert_eq!(resolve(&whitelist(), word), Some("DPSW_SET_TAILDROP"));
}
