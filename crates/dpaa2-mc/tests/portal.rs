//! The shared `McControl` contract suite over the portal backend
//! (mc-portal-backend design D13), plus the portal's own cited guards and its not-carried surface. A fake MC
//! answers each frame from the contract state: answer layouts follow the K2 harvest
//! (`tmp/mc-response-harvest/`, bead dpaa2-controlplane-lah.15.2), and answer values are
//! synthetic, mirroring the restool golden fixtures the same state reads from.

#[macro_use]
mod contract;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use dpaa2_api::contract::{JournalHandle, McControl, Recording};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::model::{DpniId, DprcId, MacAddr};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpni::{DpniCfg, LinkState};
use dpaa2_api::plan::rollback::{ActuationRecord, JournalEntry, RunJournal};
use dpaa2_hal::families::dpci::{
    GetAttributes as DpciGetAttributes, GetLinkState as DpciGetLinkState, GetPeerAttributes,
};
use dpaa2_hal::families::dpdcei::GetAttributes as DpdceiGetAttributes;
use dpaa2_hal::families::dpdmai::GetAttributes as DpdmaiGetAttributes;
use dpaa2_hal::families::dpdmux::{
    GetAttributes as DpdmuxGetAttributes, GetMaxFrameLength, IfGetCounter as DpdmuxIfGetCounter,
};
use dpaa2_hal::families::dpmac::{GetAttributes as DpmacGetAttributes, GetCounter, GetMacAddr};
use dpaa2_hal::families::dpni::{
    GetAttributes as DpniGetAttributes, GetLinkState, GetPrimaryMac, SetPrimaryMac,
};
use dpaa2_hal::families::dprc::{
    Assign, Connect, CreateContainer, CreateDpbp, CreateDpci, CreateDpcon, CreateDpdbg,
    CreateDpdmux, CreateDpio, CreateDpmcp, CreateDpni, CreateDpseci, CreateDpsw, DestroyContainer,
    DestroyDpbp, DestroyDpci, DestroyDpdmux, DestroyDpni, DestroyDpseci, DestroyDpsw, Disconnect,
    GetAttributes as DprcGetAttributes, GetConnection, GetObj, GetObjCount, GetPool, GetPoolCount,
    GetResCount, SetLocked, SetObjLabel, Unassign,
};
use dpaa2_hal::families::dprtc::GetAttributes as DprtcGetAttributes;
use dpaa2_hal::families::dpseci::{GetAttributes as DpseciGetAttributes, GetTxQueue};
use dpaa2_hal::families::dpsw::GetAttributes as DpswGetAttributes;
use dpaa2_hal::{
    Capabilities, Carrier, CommandId, Dpci, Dpdcei, Dpdmai, Dpdmux, Dpmac, DpmacCounter, Dpni,
    Dprc, Dprtc, Dpseci, Dpsw, Family, Frame, FslMcSysfs, ResponseFrame, TransportRefusal, Verb,
};
use dpaa2_mc::portal_judgment::HeldCapabilities;
use dpaa2_mc::{Backend, DispatchMc, LEDGER_PROJECTION, PortalMc, RestoolMc, Runner};

use contract::State;
use dpaa2_api::contract::fake::FakeBackend;

/// `DPSECI_CMDID_GET_API_VERSION` (`restool/mc_v10/fsl_dpseci_cmd.h`), sent on token 0.
const DPSECI_API_VERSION: CommandId = CommandId::v1(0xa09);

/// `DPRTC_CMDID_GET_API_VERSION` (`restool/mc_v10/fsl_dprtc_cmd.h`), sent on token 0.
const DPRTC_API_VERSION: CommandId = CommandId::v1(0xa10);

/// `*_CMDID_CLOSE`, base 0x800 v1 in every `restool/mc_v10/fsl_*_cmd.h`.
const CLOSE: CommandId = CommandId::v1(0x800);

/// The root dprc token, evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L207`.
const ROOT_TOKEN: u16 = 0x0093;

/// The positive `ENXIO` of the corpus's one refusal shape, `ret=-6` (evidence
/// `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1373`).
const ENXIO: i32 = 6;

/// The `ENAVAIL` a destroyed id's open returns (V-FLIP-DPSW-1 rev 1 dead-open capture).
const ENAVAIL: i32 = 119;

/// The dprc verbs the fake answers with a bare success.
const BARE_DPRC_VERBS: [CommandId; 13] = [
    SetObjLabel::ID,
    Assign::ID,
    Unassign::ID,
    Connect::ID,
    Disconnect::ID,
    SetLocked::ID,
    DestroyContainer::ID,
    DestroyDpni::ID,
    DestroyDpbp::ID,
    DestroyDpsw::ID,
    DestroyDpdmux::ID,
    DestroyDpseci::ID,
    DestroyDpci::ID,
];

/// One container row: type, id, label, and whether it is plugged.
type Row = (&'static str, u32, &'static str, bool);

/// The root container's rows. Mirrors `tests/fixtures/dprc_show.txt`, plus the contract's
/// dpdmux.2, dpsw.3, and dpseci.0.
const ROOT_ROWS: [Row; 12] = [
    ("dpmac", 17, "", true),
    ("dpni", 0, "eth0", true),
    ("dpmac", 3, "", false),
    ("dpmac", 7, "", true),
    ("dpni", 7, "wan0", true),
    ("dpbp", 0, "", true),
    ("dpdmux", 2, "mux", true),
    ("dpsw", 3, "", true),
    ("dpseci", 0, "", true),
    ("dpcon", 0, "", true),
    ("dpmcp", 1, "", true),
    ("dprc", 2, "vpp", false),
];

/// The child dprc.2's rows, mirroring the shim's `dprc show dprc.2`.
const CHILD_ROWS: [Row; 2] = [("dpni", 8, "lan1", false), ("dpbp", 4, "", true)];

/// dprc.2's rows plus a synthetic unplugged dpci.5, for the tier-C destroy.
const CHILD_ROWS_WITH_DPCI: [Row; 3] = [
    ("dpni", 8, "lan1", false),
    ("dpbp", 4, "", true),
    ("dpci", 5, "", false),
];

/// mc.global's one row: the root container.
const GLOBAL_ROWS: [Row; 1] = [("dprc", 1, "", false)];

/// mc.global's pools and their counts, the ceiling-bearing rows of
/// `tests/fixtures/mc_global_resources.txt`.
const POOLS: [(&str, u32); 3] = [("bp", 63), ("mcp", 203), ("swpch.2wq", 112)];

/// The counters `dpmac info` prints, in its order (`restool/dpmac_commands.c`:279-307).
const PRINT_ORDER: [DpmacCounter; 28] = [
    DpmacCounter::IngAllFrame,
    DpmacCounter::IngGoodFrame,
    DpmacCounter::IngErrFrame,
    DpmacCounter::IngFrameDiscard,
    DpmacCounter::IngUcastFrame,
    DpmacCounter::IngBcastFrame,
    DpmacCounter::IngMcastFrame,
    DpmacCounter::IngFrame64,
    DpmacCounter::IngFrame127,
    DpmacCounter::IngFrame255,
    DpmacCounter::IngFrame511,
    DpmacCounter::IngFrame1023,
    DpmacCounter::IngFrame1518,
    DpmacCounter::IngFrame1519Max,
    DpmacCounter::IngFrag,
    DpmacCounter::IngJabber,
    DpmacCounter::IngAlignErr,
    DpmacCounter::IngOversized,
    DpmacCounter::IngValidPauseFrame,
    DpmacCounter::IngByte,
    DpmacCounter::EgrGoodFrame,
    DpmacCounter::EgrUcastFrame,
    DpmacCounter::EgrMcastFrame,
    DpmacCounter::EgrBcastFrame,
    DpmacCounter::EgrErrFrame,
    DpmacCounter::EgrUndersized,
    DpmacCounter::EgrValidPauseFrame,
    DpmacCounter::EgrByte,
];

/// dpmac.7's counters in print order, mirroring `tests/fixtures/dpmac_info_phy.txt`.
const PHY_COUNTERS: [u64; 28] = [
    142_537, 142_530, 0, 3, 98_211, 21_044, 23_275, 51_200, 38_114, 20_590, 10_233, 8_847, 13_373,
    180, 0, 0, 1, 0, 44, 20_481_993, 131_002, 120_443, 6_120, 4_439, 0, 0, 12, 18_995_221,
];

/// dpmac.5's counters in print order, mirroring `tests/fixtures/dpmac_info_fixed.txt`.
const FIXED_COUNTERS: [u64; 28] = [
    77, 77, 0, 0, 60, 9, 8, 40, 25, 7, 3, 2, 0, 0, 0, 0, 0, 0, 0, 9_231, 64, 55, 5, 4, 0, 0, 0,
    8_102,
];

/// One dpmac's attributes and counters: `enum dpmac_eth_if` and `enum dpmac_link_type`
/// raw (`restool/mc_v9/fsl_dpmac.h`:86-121), max rate, last MAC byte.
struct DpmacFacts {
    eth_if: u8,
    link_type: u8,
    max_rate: u32,
    mac_last: u8,
    counters: [u64; 28],
}

/// XFI (8), PHY (2), 10G, MAC `..:29`: dpmac.7 of `tests/fixtures/dpmac_info_phy.txt`.
const PHY_XFI: DpmacFacts = DpmacFacts {
    eth_if: 8,
    link_type: 2,
    max_rate: 10_000,
    mac_last: 0x29,
    counters: PHY_COUNTERS,
};

/// CAUI (9), FIXED (1), 25G, MAC `..:1f`: dpmac.5 of `tests/fixtures/dpmac_info_fixed.txt`.
const FIXED_CAUI: DpmacFacts = DpmacFacts {
    eth_if: 9,
    link_type: 1,
    max_rate: 25_000,
    mac_last: 0x1f,
    counters: FIXED_COUNTERS,
};

/// Which object a minted token names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opened {
    Dprc(u32),
    Dpmac(u32),
    Dpni(u32),
    Dpsw,
    Dpdmux,
    Dpseci,
    Dpci(u32),
    Dpdcei(u32),
    Dpdmai,
    Dprtc,
}

/// The token a dprc open mints: the root's board token, another container its own.
fn dprc_token(id: u32) -> u16 {
    if id == 1 {
        ROOT_TOKEN
    } else {
        0x0100 | u16::try_from(id).expect("small id")
    }
}

/// A fake MC answering each frame from `state`. Each answer starts from the request's
/// params, as the uapi hands the caller's buffer back, and overwrites only declared
/// fields.
struct FakeMc {
    state: State,
    /// The raw `DPNI_OPT_*` mask every dpni reports.
    dpni_options: u32,
    sent: Vec<Frame>,
    open: HashMap<u16, Opened>,
    /// Every answered pair, shared so a test can read it past the wrapping layers.
    wire: Rc<RefCell<Vec<(Frame, ResponseFrame)>>>,
    /// How many creates the firmware refuses with `NO_RESOURCE` before one succeeds.
    create_refusals: usize,
    /// A dpsw destroy answers success yet leaves the dpsw openable.
    silent_dpsw_destroy: bool,
    /// What a destroyed dpdmux's open answers: an errno, or `None` to open anyway.
    dead_dpdmux_open: Option<i32>,
    /// What a destroyed dpseci's open answers: an errno, or `None` to open anyway.
    dead_dpseci_open: Option<i32>,
    /// The rows dprc.2 lists.
    child_rows: &'static [Row],
}

impl FakeMc {
    fn new(state: State) -> Self {
        Self {
            state,
            dpni_options: 0,
            sent: Vec::new(),
            open: HashMap::new(),
            wire: Rc::default(),
            create_refusals: 0,
            silent_dpsw_destroy: false,
            dead_dpdmux_open: Some(ENAVAIL),
            dead_dpseci_open: Some(ENAVAIL),
            child_rows: &CHILD_ROWS,
        }
    }

    /// The frames sent with command word `id`.
    fn sent_with(&self, id: CommandId) -> impl Iterator<Item = &Frame> {
        self.sent
            .iter()
            .filter(move |frame| frame.command_id() == id)
    }

    fn dpmac(&self, id: u32) -> DpmacFacts {
        match (self.state, id) {
            (State::DpmacFixed, _) => FIXED_CAUI,
            (_, 7) => PHY_XFI,
            // Synthetic: the census reads every root dpmac; dpmac.17 and dpmac.3 carry
            // the same facts with an all-zero MAC.
            _ => DpmacFacts {
                mac_last: 0,
                ..PHY_XFI
            },
        }
    }
}

/// Write `text` NUL-padded from params `at`.
fn put_name(answer: &mut ResponseFrame, at: usize, text: &str) {
    for offset in 0..16 {
        answer.set_param_u8(at + offset, *text.as_bytes().get(offset).unwrap_or(&0));
    }
}

/// The NUL-trimmed name at params `at` of a sent frame.
fn name_at(frame: &Frame, at: usize) -> String {
    (0..16)
        .map(|offset| frame.param_u8(at + offset))
        .take_while(|&byte| byte != 0)
        .map(char::from)
        .collect()
}

impl Carrier for FakeMc {
    #[allow(clippy::too_many_lines)] // one arm per command word, as the families grow
    fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
        self.sent.push(frame);
        let word = frame.command_id();
        let token = frame.token();
        let mut answer = ResponseFrame::new(0, token);
        for at in 0..56 {
            answer.set_param_u8(at, frame.param_u8(at));
        }
        let opened = self.open.get(&token).copied();
        let id = frame.param_u32(0);
        if word == Dprc::OPEN {
            let minted = dprc_token(id);
            self.open.insert(minted, Opened::Dprc(id));
            answer = ResponseFrame::new(0, minted);
        } else if word == Dpmac::OPEN {
            if matches!(self.state, State::DpmacReadDies) {
                return Err(TransportRefusal::TimedOut);
            }
            let minted = 0x0200 | u16::try_from(id).expect("small id");
            self.open.insert(minted, Opened::Dpmac(id));
            answer = ResponseFrame::new(0, minted);
        } else if word == Dpni::OPEN {
            let minted = 0x0300 | u16::try_from(id).expect("small id");
            self.open.insert(minted, Opened::Dpni(id));
            answer = ResponseFrame::new(0, minted);
        } else if word == Dpseci::OPEN {
            let dead = self
                .sent_with(DestroyDpseci::ID)
                .any(|f| f.param_u32(0) == id);
            if let (true, Some(errno)) = (dead, self.dead_dpseci_open) {
                return Err(TransportRefusal::Io(std::io::Error::from_raw_os_error(
                    errno,
                )));
            }
            let minted = 0x0600 | u16::try_from(id).expect("small id");
            self.open.insert(minted, Opened::Dpseci);
            answer = ResponseFrame::new(0, minted);
        } else if word == DPSECI_API_VERSION {
            // `struct dpseci_rsp_get_api_version`: 5.4, as `fixtures/dpseci_info.txt` prints.
            answer.set_param_u32(0, 5 | 4 << 16);
        } else if word == DPRTC_API_VERSION {
            // `struct dprtc_rsp_get_api_version`: 2.1, as the shim's `dprtc info` prints.
            answer.set_param_u32(0, 2 | 1 << 16);
        } else if word == Dpdmux::OPEN {
            let dead = self
                .sent_with(DestroyDpdmux::ID)
                .any(|f| f.param_u32(0) == id);
            if let (true, Some(errno)) = (dead, self.dead_dpdmux_open) {
                return Err(TransportRefusal::Io(std::io::Error::from_raw_os_error(
                    errno,
                )));
            }
            let minted = 0x0500 | u16::try_from(id).expect("small id");
            self.open.insert(minted, Opened::Dpdmux);
            answer = ResponseFrame::new(0, minted);
        } else if word == Dpsw::OPEN {
            let dead = self
                .sent_with(DestroyDpsw::ID)
                .any(|f| f.param_u32(0) == id);
            if dead && !self.silent_dpsw_destroy {
                return Err(TransportRefusal::Io(std::io::Error::from_raw_os_error(
                    ENAVAIL,
                )));
            }
            let minted = 0x0400 | u16::try_from(id).expect("small id");
            self.open.insert(minted, Opened::Dpsw);
            answer = ResponseFrame::new(0, minted);
        } else if let Some((minted, object)) = tier_c_open(word, id) {
            self.open.insert(minted, object);
            answer = ResponseFrame::new(0, minted);
        } else if word == CLOSE {
            assert!(
                self.open.remove(&token).is_some(),
                "close of an unopened token"
            );
        } else if let Some(Opened::Dprc(container)) = opened {
            self.dprc(container, word, &frame, &mut answer)?;
        } else if let Some(Opened::Dpmac(dpmac)) = opened {
            let facts = self.dpmac(dpmac);
            if word == DpmacGetAttributes::ID {
                // `struct dpmac_rsp_get_attributes` layout, evidence
                // `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L219`.
                answer.set_param_u8(0, facts.eth_if);
                answer.set_param_u8(1, facts.link_type);
                answer.set_param_u32(2, dpmac);
                answer.set_param_u32(4, facts.max_rate);
            } else if word == GetMacAddr::ID {
                // Reversed MAC at params 2, evidence `...@L223`.
                for at in 2..8 {
                    answer.set_param_u8(at, 0);
                }
                answer.set_param_u8(2, facts.mac_last);
            } else if word == GetCounter::ID {
                // le64 at params 8, evidence `...@L227`.
                let counter = frame.param_u8(0);
                let at = PRINT_ORDER
                    .iter()
                    .position(|&c| c as u8 == counter)
                    .expect("a print-order counter");
                let value = facts.counters[at];
                let words = |value: u64| u32::try_from(value).expect("one word");
                answer.set_param_u32(8, words(value & u64::from(u32::MAX)));
                answer.set_param_u32(12, words(value >> 32));
            } else {
                panic!("unexpected dpmac command {word:?}");
            }
        } else if let Some(Opened::Dpni(dpni)) = opened {
            if word == DpniGetAttributes::ID {
                answer.set_param_u32(0, self.dpni_options);
            } else if word == GetLinkState::ID {
                // `struct dpni_rsp_get_link_state` flags at params 4: dpni.7 up with the
                // board's bit 1 beside it, every other dpni bit 1 alone, which reads down.
                answer.set_param_u8(4, if dpni == 7 { 0x03 } else { 0x02 });
            } else if word == GetPrimaryMac::ID {
                // Reversed MAC at params 2; the shim fixture `dpni_info_connected.txt`
                // prints the same address, all zeros ending 0x29.
                answer.set_param_u8(2, 0x29);
            } else {
                assert_eq!(word, SetPrimaryMac::ID, "unexpected dpni command");
            }
        } else if opened == Some(Opened::Dpseci) {
            dpseci(word, &mut answer);
        } else if opened == Some(Opened::Dpdmux) {
            dpdmux(word, &frame, &mut answer);
        } else if let Some(
            object @ (Opened::Dpci(_) | Opened::Dpdcei(_) | Opened::Dpdmai | Opened::Dprtc),
        ) = opened
        {
            tier_c(object, word, &mut answer);
        } else if opened == Some(Opened::Dpsw) {
            assert_eq!(word, DpswGetAttributes::ID, "unexpected dpsw command");
            // `struct dpsw_rsp_get_attr`, mirroring the shim fake's `dpsw info`: 2 ifs, 2
            // FDBs, 16 VLANs, 1024 entries, aging 300, mem 768, 32 MC groups, C_VLAN, both
            // replicators PER_FDB, no options.
            for at in 0..32 {
                answer.set_param_u8(at, 0);
            }
            answer.set_param_u32(0, 0x0002 | 0x02 << 16);
            answer.set_param_u32(4, 16);
            answer.set_param_u32(8, 0x0400 | 0x012c << 16);
            answer.set_param_u32(12, 3);
            answer.set_param_u32(16, 0x0300 | 0x0020 << 16);
            answer.set_param_u8(22, 0x11);
        } else {
            panic!("command {word:?} on unopened token {token:#06x}");
        }
        self.wire.borrow_mut().push((frame, answer));
        Ok(answer)
    }
}

/// A dpseci-token command, answering dpseci.0 of `fixtures/dpseci_info.txt`: eight queues
/// each way at priority 2, plus the `HAS_CG` option (0x20) `info` never prints.
fn dpseci(word: CommandId, answer: &mut ResponseFrame) {
    if word == DpseciGetAttributes::ID {
        answer.set_param_u32(0, 0);
        answer.set_param_u32(8, 0x0808);
        answer.set_param_u32(16, 0x20);
    } else {
        assert_eq!(word, GetTxQueue::ID, "unexpected dpseci command");
        answer.set_param_u8(8, 2);
    }
}

/// A dpdmux-token command, answering dpdmux.2 as `contract::dpdmux_info_text` prints it.
fn dpdmux(word: CommandId, frame: &Frame, answer: &mut ResponseFrame) {
    if word == DpdmuxGetAttributes::ID {
        // `struct dpdmux_rsp_get_attr` V2: MAC (2), manip NONE, one downlink, mem 0,
        // default 0, id 2, BRIDGE_EN.
        for at in 0..32 {
            answer.set_param_u8(at, 0);
        }
        answer.set_param_u32(0, 0x0001_0002);
        answer.set_param_u32(16, 2);
        answer.set_param_u32(24, 0x2);
    } else if word == GetMaxFrameLength::ID {
        answer.set_param_u32(0, 1536);
    } else {
        assert_eq!(word, DpdmuxIfGetCounter::ID, "unexpected dpdmux command");
        let value = 100 * u32::from(frame.param_u8(0)) + u32::from(frame.param_u8(2));
        answer.set_param_u32(8, value);
        answer.set_param_u32(12, 0);
    }
}

/// The token a tier-C open mints and the object it names, `None` for any other word.
fn tier_c_open(word: CommandId, id: u32) -> Option<(u16, Opened)> {
    let (base, object) = if word == Dpci::OPEN {
        (0x0700, Opened::Dpci(id))
    } else if word == Dpdcei::OPEN {
        (0x0800, Opened::Dpdcei(id))
    } else if word == Dpdmai::OPEN {
        (0x0900, Opened::Dpdmai)
    } else if word == Dprtc::OPEN {
        (0x0a00, Opened::Dprtc)
    } else {
        return None;
    };
    Some((base | u16::try_from(id).expect("small id"), object))
}

/// A tier-C token command, answering `object` as `contract::TIER_C_INFO` prints it: dpci.0
/// two priorities, peer dpci.1 at two, link up; dpci.3 one priority, peer id -1, link down;
/// dpdcei.0/1 raw engines 0 and 1, plus dpdcei.2 on an unknown raw 7 restool has no text
/// for; dpdmai.0 two priorities, four queues,
/// `CG_PER_PRIORITY`; dprtc.0.
fn tier_c(object: Opened, word: CommandId, answer: &mut ResponseFrame) {
    match object {
        Opened::Dpci(id) if word == DpciGetAttributes::ID => {
            // `struct dpci_rsp_get_attr`: id at 0, priorities at 6.
            answer.set_param_u32(0, id);
            answer.set_param_u8(6, if id == 0 { 2 } else { 1 });
        }
        Opened::Dpci(id) if word == GetPeerAttributes::ID => {
            // `struct dpci_rsp_get_peer_attr`: peer id at 0, its priorities at 8.
            answer.set_param_u32(0, if id == 0 { 1 } else { u32::MAX });
            answer.set_param_u8(8, if id == 0 { 2 } else { 0 });
        }
        Opened::Dpci(id) if word == DpciGetLinkState::ID => {
            answer.set_param_u8(0, u8::from(id == 0));
        }
        Opened::Dpdcei(id) if word == DpdceiGetAttributes::ID => {
            // `struct dpdcei_rsp_get_attr`: id at 0, raw engine at 4.
            answer.set_param_u32(0, id);
            answer.set_param_u8(4, [0, 1, 7][id as usize]);
        }
        Opened::Dpdmai if word == DpdmaiGetAttributes::ID => {
            // `struct dpdmai_rsp_get_attr`: id at 0, priorities 4, queues 5, options at 8.
            answer.set_param_u32(0, 0);
            answer.set_param_u8(4, 2);
            answer.set_param_u8(5, 4);
            answer.set_param_u32(8, 0x1);
        }
        Opened::Dprtc if word == DprtcGetAttributes::ID => {
            // `struct dprtc_rsp_get_attributes`: id at 4, after a pad word.
            answer.set_param_u32(4, 0);
        }
        _ => panic!("unexpected {object:?} command {word:?}"),
    }
}

impl FakeMc {
    /// A dprc-token command over `container`: the root, its child dprc.2, or mc.global.
    fn dprc(
        &mut self,
        container: u32,
        word: CommandId,
        frame: &Frame,
        answer: &mut ResponseFrame,
    ) -> Result<(), TransportRefusal> {
        let rows: &[Row] = match container {
            0 => &GLOBAL_ROWS,
            2 => self.child_rows,
            _ => &ROOT_ROWS,
        };
        if word == GetObjCount::ID {
            answer.set_param_u32(4, u32::try_from(rows.len()).expect("row count"));
        } else if word == DprcGetAttributes::ID {
            // `struct dprc_rsp_get_attributes`: id, icid 5, the restool default options
            // (SPAWN | ALLOC | OBJ_CREATE | IRQ_CFG), portal id, as the shim's `dprc info`.
            answer.set_param_u32(0, container);
            answer.set_param_u32(4, 5);
            answer.set_param_u32(8, 0x47);
            answer.set_param_u32(12, container);
        } else if word == GetPoolCount::ID {
            answer.set_param_u32(0, u32::try_from(POOLS.len()).expect("pool count"));
        } else if word == GetPool::ID {
            put_name(answer, 8, POOLS[frame.param_u32(0) as usize].0);
        } else if word == GetResCount::ID {
            let pool = name_at(frame, 8);
            let (_, count) = POOLS
                .iter()
                .find(|(name, _)| *name == pool)
                .expect("a pool");
            answer.set_param_u32(0, *count);
        } else if word == GetObj::ID {
            // `struct dprc_rsp_get_obj` layout, evidence
            // `V-DPDMUX-4/capture-00-selftest@L13`; values per row type from that capture.
            let (obj_type, id, label, plugged) = rows[frame.param_u32(0) as usize];
            let (irq, regions, major, minor) = match obj_type {
                "dpmac" => (1, 0, 4, 10),
                "dpni" => (1, 0, 8, 5),
                "dpbp" => (0, 0, 3, 4),
                "dpcon" => (0, 0, 3, 3),
                _ => (1, 1, 4, 1),
            };
            answer.set_param_u32(0, 0);
            answer.set_param_u32(4, id);
            answer.set_param_u32(8, 0x1957 | (irq << 16) | (regions << 24));
            // DPRC_OBJ_STATE_PLUGGED 0x2 (`restool/mc_v10/fsl_dprc.h`:241).
            answer.set_param_u32(12, if plugged { 0x2 } else { 0 });
            answer.set_param_u32(16, major | (minor << 16));
            answer.set_param_u32(20, 0);
            put_name(answer, 24, obj_type);
            put_name(answer, 40, label);
        } else if word == GetConnection::ID {
            // `struct dprc_rsp_get_connection` layout, evidence
            // `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L225`: dpmac.7 meets dpni.0
            // interface 0, link up; every other end has no connection.
            // dpdmux.2 faces dpmac.4 (link up) on interface 0 and dpni.7 (link down) on 1, as
            // `contract::dpdmux_info_text` prints them.
            let (ty, id, interface) = (name_at(frame, 8), frame.param_u32(0), frame.param_u32(4));
            let (peer, peer_id, state) = match (ty.as_str(), id, interface & 0xffff) {
                ("dpmac", 7, _) => ("dpni", 0, 1),
                ("dpni", 0, 0) => ("dpmac", 7, 1),
                ("dpdmux", 2, 0) => ("dpmac", 4, 1),
                ("dpdmux", 2, 1) => ("dpni", 7, 0),
                _ => ("", 0, u32::MAX),
            };
            answer.set_param_u32(24, peer_id);
            answer.set_param_u32(28, 0);
            put_name(answer, 32, peer);
            answer.set_param_u32(48, state);
        } else if word == CreateDpni::ID {
            if matches!(self.state, State::DpniCreateRefused) {
                return Err(TransportRefusal::Io(std::io::Error::from_raw_os_error(
                    ENXIO,
                )));
            }
            if self.create_refusals > 0 {
                self.create_refusals -= 1;
                // MC_CMD_STATUS_NO_RESOURCE, a firmware verdict with an answer frame.
                *answer = ResponseFrame::new(0x8, frame.token());
                return Ok(());
            }
            // `struct mc_rsp_create` id at params 0, synthetic dpni.7.
            answer.set_param_u32(0, 7);
        } else if word == CreateDpseci::ID {
            // Synthetic dpseci.6.
            answer.set_param_u32(0, 6);
        } else if word == CreateDpdmux::ID {
            // Synthetic dpdmux.5.
            answer.set_param_u32(0, 5);
        } else if word == CreateDpsw::ID {
            // Synthetic dpsw.3.
            answer.set_param_u32(0, 3);
        } else if word == CreateDpio::ID {
            // Synthetic dpio.4.
            answer.set_param_u32(0, 4);
        } else if word == CreateDpbp::ID {
            answer.set_param_u32(0, 1);
        } else if word == CreateDpmcp::ID {
            answer.set_param_u32(0, 2);
        } else if word == CreateDpcon::ID {
            answer.set_param_u32(0, 3);
        } else if word == CreateDpci::ID {
            // Synthetic dpci.9.
            answer.set_param_u32(0, 9);
        } else if word == CreateDpdbg::ID {
            answer.set_param_u32(0, 0);
        } else if word == CreateContainer::ID {
            // `struct dprc_rsp_create_container` child id at params 8, synthetic dprc.3.
            answer.set_param_u32(8, 3);
        } else {
            assert!(
                BARE_DPRC_VERBS.contains(&word),
                "unexpected dprc command {word:?}"
            );
        }
        Ok(())
    }
}

const HELD: HeldCapabilities = HeldCapabilities {
    effective: Capabilities::NET_ADMIN,
};

/// A sysfs tree with no devices, so no object reads as driver-bound.
fn no_bindings() -> FslMcSysfs {
    FslMcSysfs::new("dprc.1").with_devices_root(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/no-such-sysfs"
    ))
}

fn portal(mc: FakeMc) -> PortalMc<FakeMc> {
    PortalMc::new(
        mc,
        HELD,
        1,
        no_bindings(),
        dpaa2_trace::Provenance::ObservedFake,
    )
    .with_queues(1)
}

/// The label stamps the fake MC was sent, from the `SET_OBJ_LABEL` frames
/// (`struct dprc_cmd_set_obj_label`: id at params 0, label at 8, type at 24).
fn labels(mc: &FakeMc) -> Vec<(String, String)> {
    mc.sent_with(SetObjLabel::ID)
        .map(|frame| {
            let object = format!("{}.{}", name_at(frame, 24), frame.param_u32(0));
            (object, name_at(frame, 8))
        })
        .collect()
}

/// The objects the fake MC was told to plug, from the plugging `ASSIGN` frames.
fn plugs(mc: &FakeMc) -> Vec<String> {
    mc.sent_with(Assign::ID)
        .filter_map(Assign::decode_operands)
        .filter(|Assign(_, _, _, plugged)| *plugged)
        .map(|Assign(_, ty, id, _)| format!("{ty:?}.{id}").to_lowercase())
        .collect()
}

/// The portal realizes each contract state from the fake MC.
fn portal_backend() -> contract::Backend<PortalMc<FakeMc>> {
    contract::Backend {
        build: |state| portal(FakeMc::new(state)),
        labels_stamped: |mc| labels(&mc.carrier()),
        plugged: |mc| plugs(&mc.carrier()),
    }
}

/// The dispatch-altitude cases reach the portal through the dispatch with every family on
/// it: the portal never runs those composites itself, so this is the honest unforked
/// reading (portal-carried-surface design D4). The restool slot is never reached.
fn portal_dispatch_backend() -> contract::Backend<DispatchMc<PortalMc<FakeMc>, PortalMc<FakeMc>>> {
    contract::Backend {
        build: |state| {
            let all_portal = LEDGER_PROJECTION.map(|(family, _)| (family, Backend::Portal));
            let unreached = portal(FakeMc::new(state));
            let portal = portal(FakeMc::new(state));
            DispatchMc::with_projection(
                unreached,
                portal,
                FakeBackend::DEFAULT_ROOT,
                &all_portal,
                false,
            )
        },
        labels_stamped: |mc| labels(&mc.portal().carrier()),
        plugged: |mc| plugs(&mc.portal().carrier()),
    }
}

mod portal_contract {
    use super::{portal_backend, portal_dispatch_backend};
    mc_contract_suite!(portal_backend());
    mc_contract_suite!(@dispatch portal_dispatch_backend());
}

#[test]
fn set_mac_under_no_mac_filter_is_refused_before_the_write() {
    let mut mc = FakeMc::new(State::Populated);
    // DPNI_OPT_NO_MAC_FILTER (`restool/mc_v10/fsl_dpni.h`:86).
    mc.dpni_options = 0x2;
    let backend = portal(mc);
    let err = backend
        .set_mac(DpniId::new(7), MacAddr::new([2, 0, 0, 0, 0, 7]))
        .expect_err("guarded");
    assert!(
        matches!(&err, Error::RestoolGuard { detail } if detail.contains("NO_MAC_FILTER")),
        "got {err:?}"
    );
    let carrier = backend.carrier();
    assert_eq!(carrier.sent_with(SetPrimaryMac::ID).count(), 0);
    assert_eq!(carrier.sent.last().map(Frame::command_id), Some(CLOSE));
}

// Only bit 0 maps: a flags byte with bit 1 alone reads down, as restool prints it
// (ruling R7 on bead dpaa2-controlplane-teb.8).
#[test]
fn a_link_state_without_bit_0_reads_down() {
    let backend = portal(FakeMc::new(State::Populated));
    let state = backend.dpni_get_link_state(DpniId::new(0)).expect("read");
    assert_eq!(state, LinkState::Down);
    assert_eq!(backend.carrier().sent_with(GetLinkState::ID).count(), 1);
}

#[test]
fn destroy_of_a_driver_bound_dpni_is_refused_before_any_frame() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("portal-bound-sysfs");
    let device = root.join("dprc.1/dpni.7");
    std::fs::create_dir_all(&device).expect("fixture tree");
    let link = device.join("driver");
    if std::fs::symlink_metadata(&link).is_err() {
        std::os::unix::fs::symlink("../../drivers/fsl_dpaa2_eth", &link).expect("driver link");
    }
    let backend = PortalMc::new(
        FakeMc::new(State::Populated),
        HELD,
        1,
        FslMcSysfs::new("dprc.1").with_devices_root(&root),
        dpaa2_trace::Provenance::ObservedFake,
    );
    let err = backend.destroy(DpniId::new(7)).expect_err("guarded");
    assert!(
        matches!(&err, Error::RestoolGuard { detail } if detail.contains("bound to driver")),
        "got {err:?}"
    );
    assert_eq!(backend.carrier().sent, []);
}

#[test]
fn destroy_of_an_absent_dpni_is_refused_after_the_walk() {
    let backend = portal(FakeMc::new(State::Populated));
    let err = backend.destroy(DpniId::new(9)).expect_err("absent");
    assert!(
        matches!(&err, Error::RestoolGuard { detail } if detail == "dpni.9 does not exist"),
        "got {err:?}"
    );
    assert_eq!(backend.carrier().sent_with(DestroyDpni::ID).count(), 0);
}

// The destroy answered success but the re-open still opens: no absence witness (R-3.3-2).
#[test]
fn a_dpsw_surviving_its_destroy_is_a_backend_failure() {
    use dpaa2_api::core::family::Family as F;
    use dpaa2_api::core::model::ObjectRef;
    let mut mc = FakeMc::new(State::Populated);
    mc.silent_dpsw_destroy = true;
    let backend = portal(mc);
    let err = backend
        .destroy_dpsw(None, &ObjectRef::new(F::Dpsw, 3))
        .expect_err("survived");
    assert!(
        matches!(&err, Error::Backend(detail) if detail.contains("still present")),
        "got {err:?}"
    );
    assert_eq!(backend.carrier().sent_with(DestroyDpsw::ID).count(), 1);
}

// The dpdmux re-open that still opens is no absence witness; any other refusal propagates.
#[test]
fn a_dpdmux_destroy_without_its_absence_witness_fails() {
    use dpaa2_api::core::family::Family as F;
    use dpaa2_api::core::model::ObjectRef;
    let dpdmux = ObjectRef::new(F::Dpdmux, 2);
    let mut mc = FakeMc::new(State::Populated);
    mc.dead_dpdmux_open = None;
    let err = portal(mc)
        .destroy_dpdmux(None, &dpdmux)
        .expect_err("survived");
    assert!(
        matches!(&err, Error::Backend(detail) if detail.contains("still present")),
        "got {err:?}"
    );
    let mut mc = FakeMc::new(State::Populated);
    mc.dead_dpdmux_open = Some(ENXIO);
    let backend = portal(mc);
    let err = backend
        .destroy_dpdmux(None, &dpdmux)
        .expect_err("undecided");
    assert!(
        matches!(&err, Error::PortalAmbiguous { errno: ENXIO, .. }),
        "got {err:?}"
    );
    assert_eq!(backend.carrier().sent_with(DestroyDpdmux::ID).count(), 1);
}

// The dpseci destroy takes the refused re-open as its absence witness; a re-open that
// still opens is no witness, and any other refusal propagates.
#[test]
fn a_dpseci_destroy_reads_back_its_absence() {
    use dpaa2_api::core::family::Family as F;
    use dpaa2_api::core::model::ObjectRef;
    let dpseci = ObjectRef::new(F::Dpseci, 0);
    let backend = portal(FakeMc::new(State::Populated));
    backend
        .destroy_dpseci(None, &dpseci)
        .expect("absence witnessed");
    assert_eq!(backend.carrier().sent_with(DestroyDpseci::ID).count(), 1);
    let mut mc = FakeMc::new(State::Populated);
    mc.dead_dpseci_open = None;
    let err = portal(mc)
        .destroy_dpseci(None, &dpseci)
        .expect_err("survived");
    assert!(
        matches!(&err, Error::Backend(detail) if detail.contains("still present")),
        "got {err:?}"
    );
    let mut mc = FakeMc::new(State::Populated);
    mc.dead_dpseci_open = Some(ENXIO);
    let err = portal(mc)
        .destroy_dpseci(None, &dpseci)
        .expect_err("undecided");
    assert!(
        matches!(&err, Error::PortalAmbiguous { errno: ENXIO, .. }),
        "got {err:?}"
    );
}

// Each dprc actuation sends its one verb on the right token: the wiring on the root's,
// the move and return on the parent's, the lock on the child's parent's
// (portal-carried-surface task 3.7).
#[test]
fn each_dprc_actuation_sends_its_one_verb() {
    use dpaa2_api::core::family::Family as F;
    use dpaa2_api::core::model::ObjectRef;
    use dpaa2_hal::{Endpoint, ObjectType};
    let mc = portal(FakeMc::new(State::Populated));
    let (root, child) = (FakeBackend::DEFAULT_ROOT, DprcId::new(2));
    mc.connect_switch_port(
        root,
        ObjectRef::new(F::Dpsw, 3),
        1,
        ObjectRef::new(F::Dpni, 7),
    )
    .unwrap();
    mc.dprc_disconnect(root, DpniId::new(0)).unwrap();
    mc.dprc_assign(root, ObjectRef::new(F::Dpmac, 3), Some(child), None)
        .unwrap();
    mc.dprc_unassign(root, child, ObjectRef::new(F::Dpni, 8))
        .unwrap();
    mc.dprc_set_locked(child, true).unwrap();
    let carrier = mc.carrier();
    let end = |object, id, interface| Endpoint {
        object,
        id,
        interface,
    };
    let on_root = |id| {
        let frames: Vec<&Frame> = carrier.sent_with(id).collect();
        assert_eq!(frames.len(), 1, "{id:?}");
        assert_eq!(frames[0].token(), ROOT_TOKEN, "{id:?}");
        *frames[0]
    };
    assert_eq!(
        Connect::decode_operands(&on_root(Connect::ID)),
        Some(Connect(
            end(ObjectType::Dpsw, 3, 1),
            end(ObjectType::Dpni, 7, 0)
        ))
    );
    assert_eq!(
        Disconnect::decode_operands(&on_root(Disconnect::ID)),
        Some(Disconnect(end(ObjectType::Dpni, 0, 0)))
    );
    assert_eq!(
        Assign::decode_operands(&on_root(Assign::ID)),
        Some(Assign(2, ObjectType::Dpmac, 3, false))
    );
    assert_eq!(
        Unassign::decode_operands(&on_root(Unassign::ID)),
        Some(Unassign(2, ObjectType::Dpni, 8))
    );
    assert_eq!(
        SetLocked::decode_operands(&on_root(SetLocked::ID)),
        Some(SetLocked(2, true))
    );
}

#[test]
fn the_container_lifecycle_sends_create_and_destroy_on_the_parent() {
    use dpaa2_api::families::dprc::Options;
    use dpaa2_hal::Label;
    let mc = portal(FakeMc::new(State::Populated));
    let edge = ConstructName::from("edge");
    assert_eq!(
        mc.dprc_create(FakeBackend::DEFAULT_ROOT, Options::DEFAULT, &edge)
            .unwrap(),
        DprcId::new(3)
    );
    mc.dprc_destroy(DprcId::new(2)).unwrap();
    let carrier = mc.carrier();
    let create: Vec<&Frame> = carrier.sent_with(CreateContainer::ID).collect();
    assert_eq!(create.len(), 1);
    assert_eq!(create[0].token(), ROOT_TOKEN);
    let label = "edge".parse::<Label>().unwrap();
    assert_eq!(
        CreateContainer::decode_operands(create[0]),
        Some(CreateContainer(0x47, Some(label)))
    );
    let destroy: Vec<&Frame> = carrier.sent_with(DestroyContainer::ID).collect();
    assert_eq!(destroy.len(), 1);
    assert_eq!(destroy[0].token(), ROOT_TOKEN);
    assert_eq!(
        DestroyContainer::decode_operands(destroy[0]),
        Some(DestroyContainer(2))
    );
}

// restool's move guard: a plugged object refuses before any assign is sent
// (`restool/dprc_commands.c`:1578-1587).
#[test]
fn moving_a_plugged_object_is_refused_before_the_assign() {
    use dpaa2_api::core::family::Family as F;
    use dpaa2_api::core::model::ObjectRef;
    let mc = portal(FakeMc::new(State::Populated));
    let err = mc
        .dprc_assign(
            FakeBackend::DEFAULT_ROOT,
            ObjectRef::new(F::Dpni, 7),
            Some(DprcId::new(2)),
            None,
        )
        .expect_err("guarded");
    assert!(
        matches!(&err, Error::RestoolGuard { detail } if detail.contains("currently in plugged state")),
        "got {err:?}"
    );
    assert_eq!(mc.carrier().sent_with(Assign::ID).count(), 0);
}

#[test]
fn an_uncarried_method_is_the_one_not_carried_refusal() {
    // Dispatch-altitude composites never run whole here (portal-carried-surface design D4).
    let backend = portal(FakeMc::new(State::Populated));
    let err = create_wan0(&backend).expect_err("not carried");
    assert!(
        matches!(
            &err,
            Error::NotCarried {
                method: "create_dpni"
            }
        ),
        "got {err:?}"
    );
    assert_eq!(backend.carrier().sent, []);
}

// A tier-C create is the one shaped child create on the container's token: the priority
// count carried, the options word zero-filled (DPCI-I2; tier-c-families design D8).
#[test]
fn a_shaped_dpci_create_sends_its_priorities_and_a_zero_options_word() {
    use dpaa2_api::contract::{Applied, CreateShape, Primitive, WireControl};
    use dpaa2_api::core::family::Family as F;
    use dpaa2_api::core::model::ObjectRef;
    use dpaa2_api::families::dpci::Priorities;
    use dpaa2_hal::DpciCreate;
    let mc = portal(FakeMc::new(State::Populated));
    let a = mc.actuate(&Primitive::Create {
        family: F::Dpci,
        container: DprcId::new(2),
        flags: None,
        shape: Some(CreateShape::Dpci(Priorities::new(2).expect("in range"))),
    });
    assert!(
        matches!(a.outcome, Ok(Ok(Applied::Created(o))) if o == ObjectRef::new(F::Dpci, 9)),
        "{:?}",
        a.outcome
    );
    let carrier = mc.carrier();
    let create: Vec<&Frame> = carrier.sent_with(CreateDpci::ID).collect();
    assert_eq!(create.len(), 1);
    assert_eq!(create[0].token(), dprc_token(2));
    assert_eq!(
        CreateDpci::decode_operands(create[0]),
        Some(CreateDpci(DpciCreate {
            num_of_priorities: 2,
            options: 0,
        }))
    );
    assert_eq!(create[0].param_u8(0), 2);
    assert_eq!(create[0].param_u32(16), 0);
}

// The dpdbg create is root-pinned as `cmd_dpdbg_create` sends it: the root's token, id 0,
// and the root as its container, whatever container the step names
// (`restool/dpdbg_commands.c`:724-730).
#[test]
fn a_dpdbg_create_rides_the_root_with_id_zero() {
    use dpaa2_api::contract::{CreateShape, Primitive, WireControl};
    use dpaa2_api::core::family::Family as F;
    use dpaa2_hal::DpdbgCreate;
    let mc = portal(FakeMc::new(State::Populated));
    let a = mc.actuate(&Primitive::Create {
        family: F::Dpdbg,
        container: DprcId::new(2),
        flags: None,
        shape: Some(CreateShape::Dpdbg),
    });
    assert!(matches!(a.outcome, Ok(Ok(_))), "{:?}", a.outcome);
    let carrier = mc.carrier();
    let create: Vec<&Frame> = carrier.sent_with(CreateDpdbg::ID).collect();
    assert_eq!(create.len(), 1);
    assert_eq!(create[0].token(), ROOT_TOKEN);
    assert_eq!(
        CreateDpdbg::decode_operands(create[0]),
        Some(CreateDpdbg(DpdbgCreate {
            dpdbg_id: 0,
            dpdbg_container_id: 1,
        }))
    );
}

// A tier-C destroy finds its parent in the walk and sends the family's destroy on the
// parent's token (tier-c-families design D8).
#[test]
fn a_dpci_destroy_rides_its_parents_token() {
    use dpaa2_api::contract::{Applied, Primitive, WireControl};
    use dpaa2_api::core::family::Family as F;
    use dpaa2_api::core::model::ObjectRef;
    let mut fake = FakeMc::new(State::Populated);
    fake.child_rows = &CHILD_ROWS_WITH_DPCI;
    let mc = portal(fake);
    let a = mc.actuate(&Primitive::Destroy {
        object: ObjectRef::new(F::Dpci, 5),
    });
    assert!(
        matches!(a.outcome, Ok(Ok(Applied::Done))),
        "{:?}",
        a.outcome
    );
    let carrier = mc.carrier();
    let destroy: Vec<&Frame> = carrier.sent_with(DestroyDpci::ID).collect();
    assert_eq!(destroy.len(), 1);
    assert_eq!(destroy[0].token(), dprc_token(2));
    assert_eq!(
        DestroyDpci::decode_operands(destroy[0]),
        Some(DestroyDpci(5))
    );
}

/// The answered pairs a [`FakeMc`] saw, readable past the recording layer.
type Wire = Rc<RefCell<Vec<(Frame, ResponseFrame)>>>;

/// A restool runner that keeps each argv and answers `dpdmux info` with the contract's
/// dpdmux.2, every other run empty.
#[derive(Default)]
struct Runs(Rc<RefCell<Vec<Vec<String>>>>);

impl Runner for Runs {
    fn run(&self, args: &[&str]) -> Result<String, Error> {
        self.0
            .borrow_mut()
            .push(args.iter().map(|s| (*s).to_owned()).collect());
        Ok(if args.starts_with(&["dpdmux", "info"]) {
            contract::dpdmux_info_text()
        } else {
            String::new()
        })
    }
}

// restool asserts on an unknown engine (`print_dpdcei_engine`,
// `restool/dpdcei_commands.c`:164-178), so the raw has no restool twin: only the portal
// reads it, as `None` (tier-c-families design D8).
#[test]
fn an_unknown_raw_dpdcei_engine_reads_none() {
    use dpaa2_api::contract::{Probe, Readback, WireRead};
    use dpaa2_api::families::dpdcei::DpdceiAttributes;
    let backend = portal(FakeMc::new(State::Populated));
    let dpdcei = dpaa2_api::core::model::ObjectRef::new(dpaa2_api::core::family::Family::Dpdcei, 2);
    assert_eq!(
        backend
            .read(&Probe::DpdceiAttributes { dpdcei })
            .expect("dpdcei read"),
        Readback::DpdceiAttributes(DpdceiAttributes {
            id: Some(2),
            engine: None
        })
    );
}

// restool reads no stats for an unconnected uplink, so the port read skips interface 0
// with no frame and reads it unread (`restool/dpdmux_commands.c`:342-347).
#[test]
fn a_skipped_uplink_reads_unread_with_no_frame() {
    use dpaa2_api::contract::{Probe, Readback, WireRead};
    use dpaa2_api::families::dpsw::DpswCounterRead;
    let backend = portal(FakeMc::new(State::Populated));
    let probe = Probe::DpdmuxPorts {
        dpdmux: dpaa2_api::core::model::ObjectRef::new(dpaa2_api::core::family::Family::Dpdmux, 2),
        interfaces: 2,
        skip_uplink: true,
    };
    let Ok(Readback::DpdmuxPorts(ports)) = backend.read(&probe) else {
        panic!("ports");
    };
    assert_eq!(ports[&0].max_frame_length, None);
    assert!(
        ports[&0]
            .counters
            .rows()
            .iter()
            .all(|(_, r)| *r == DpswCounterRead::Unread)
    );
    assert_eq!(ports[&1].max_frame_length, Some(1536));
    assert_eq!(
        backend.carrier().sent_with(GetMaxFrameLength::ID).count(),
        1
    );
}

// Mid-campaign, with dpseci flipped and dprc on restool, the create rides the portal and
// restool then plugs and labels, in restool's pool order. The all-portal contract cannot run
// this create: the hal names no dpseci object type for the portal's plug and label
// (portal-carried-surface design D4; bead dpaa2-controlplane-teb.11).
#[test]
fn a_flipped_dpseci_create_plugs_then_labels_on_restool() {
    use dpaa2_api::families::dpseci::{DpseciCfg, OptionMask};
    let dpseci = dpaa2_api::core::family::Family::Dpseci;
    let flipped = [(dpseci, Backend::Portal)];
    let runs = Runs::default();
    let calls = Rc::clone(&runs.0);
    let mc = DispatchMc::with_projection(
        RestoolMc::with_runner(runs, DprcId::new(1)),
        portal(FakeMc::new(State::Populated)),
        FakeBackend::DEFAULT_ROOT,
        &flipped,
        false,
    );
    let cfg = DpseciCfg::new(OptionMask::empty(), 2, vec![2, 2]).expect("envelope");
    let created = mc.create_dpseci_in(Some(DprcId::new(2)), &cfg, &ConstructName::from("sec"));
    assert_eq!(
        created.expect("create"),
        dpaa2_api::core::model::ObjectRef::new(dpseci, 6)
    );
    assert_eq!(mc.portal().carrier().sent_with(CreateDpseci::ID).count(), 1);
    assert_eq!(
        calls.borrow().clone(),
        [
            vec![
                "dprc",
                "assign",
                "dprc.2",
                "--object=dpseci.6",
                "--plugged=1"
            ],
            vec!["dprc", "set-label", "dpseci.6", "--label=sec"],
        ]
    );
}

// Mid-campaign, with dpdmux flipped and dprc on restool, the attributes and each port's own
// readout come from the portal and the plugged bit and far ends from restool, and the
// assembled detail equals restool's own one-spawn assembly field for field
// (portal-carried-surface design D4).
#[test]
fn a_flipped_dpdmux_observe_assembles_what_restool_assembles() {
    let restool = || RestoolMc::with_runner(Runs::default(), DprcId::new(1));
    let dpdmux = dpaa2_api::core::model::ObjectRef::new(dpaa2_api::core::family::Family::Dpdmux, 2);
    let whole = restool()
        .observe_dpdmux(FakeBackend::DEFAULT_ROOT, dpdmux)
        .expect("restool");
    let flipped = [(dpaa2_api::core::family::Family::Dpdmux, Backend::Portal)];
    let mc = DispatchMc::with_projection(
        restool(),
        portal(FakeMc::new(State::Populated)),
        FakeBackend::DEFAULT_ROOT,
        &flipped,
        false,
    );
    assert_eq!(
        mc.observe_dpdmux(FakeBackend::DEFAULT_ROOT, dpdmux)
            .expect("composed"),
        whole
    );
    let portal = mc.portal().carrier();
    assert_eq!(portal.sent_with(DpdmuxGetAttributes::ID).count(), 1);
    assert_eq!(
        portal.sent_with(GetConnection::ID).count(),
        0,
        "far ends ride restool"
    );
}

/// The dispatch mid-campaign: dpni flipped onto the portal, dprc still on restool.
type MidCampaign = DispatchMc<RestoolMc<Runs>, PortalMc<FakeMc>>;

/// A recording dispatch over `mc` with dpni flipped, its run journal, and the pairs the
/// fake answered: the create leg rides the portal, the label leg restool
/// (portal-carried-surface design D4). An unsized create sends `num_queues` 0, as the
/// board session below did.
fn recorded(mc: FakeMc) -> (Recording<MidCampaign>, JournalHandle, Wire) {
    let wire = Rc::clone(&mc.wire);
    let journal: JournalHandle = Rc::new(RefCell::new(RunJournal::new()));
    let portal = PortalMc::new(
        mc,
        HELD,
        1,
        no_bindings(),
        dpaa2_trace::Provenance::ObservedFake,
    )
    .with_queues(0);
    let restool = RestoolMc::with_runner(Runs::default(), DprcId::new(1));
    let flipped = [(dpaa2_api::core::family::Family::Dpni, Backend::Portal)];
    let backend =
        DispatchMc::with_projection(restool, portal, FakeBackend::DEFAULT_ROOT, &flipped, false);
    (Recording::new(backend, Rc::clone(&journal)), journal, wire)
}

fn create_wan0(mc: &impl McControl) -> Result<DpniId, Error> {
    mc.create_dpni(&ConstructName::from("wan0"), &DpniCfg::defaults())
}

/// One board session in the root container: open, an unsized dpni create, close
/// (evidence `V-HARVEST-1/capture-phase-3-dprc-wiring@L12`, `@L14`, `@L16`).
const BOARD_OPEN: [u8; 64] = [
    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x51, 0x80, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];
const BOARD_CREATE: [u8; 64] = [
    0x00, 0x00, 0x01, 0x00, 0x33, 0x01, 0x17, 0x90, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];
const BOARD_CLOSE: [u8; 64] = [
    0x00, 0x00, 0x01, 0x00, 0x33, 0x01, 0x01, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

/// A board frame under the fake's root token: the board minted 0x0133, the fake mints
/// [`ROOT_TOKEN`], and every other byte stays the board's.
fn under_root_token(mut captured: [u8; 64]) -> [u8; 64] {
    if captured[4..6] != [0, 0] {
        captured[4..6].copy_from_slice(&ROOT_TOKEN.to_le_bytes());
    }
    captured
}

/// The row's captures are contiguous, and each one is the pair the fake answered at
/// its seq: the tee stamps every answered pair, so seq indexes the fake's wire.
fn assert_witnessed(entry: &JournalEntry, wire: &[(Frame, ResponseFrame)]) {
    let first = entry.captures.first().expect("a session").seq;
    for (offset, capture) in (0..).zip(&entry.captures) {
        assert_eq!(capture.seq, first + offset, "contiguous seqs");
        let (command, response) = wire[usize::try_from(capture.seq).expect("small seq")];
        assert_eq!(capture.command, command.bytes(), "seq {}", capture.seq);
        assert_eq!(capture.response, response.bytes(), "seq {}", capture.seq);
    }
}

fn names(entry: &JournalEntry) -> Vec<(&'static str, &'static str)> {
    entry
        .captures
        .iter()
        .map(|capture| (capture.family, capture.verb))
        .collect()
}

/// A create leg's session as the portal sends it; the create is filed under its target
/// family (mc-portal-backend design D4).
const CREATE_SESSION: [(&str, &str); 3] = [("dprc", "open"), ("dpni", "create"), ("dprc", "close")];

// Spec "A journaled actuation carries its frames": the row holds the observed id and
// the portal leg's whole session, named, in wire order, byte-equal to the board's frames;
// the label leg rides restool, which carries no frames (ADR-0027).
#[test]
fn a_journaled_create_carries_its_whole_session() {
    let (mc, journal, wire) = recorded(FakeMc::new(State::Populated));
    let dpni = create_wan0(&mc).expect("create");
    let journal = journal.borrow();
    let rows: Vec<&JournalEntry> = journal.entries().collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].record,
        ActuationRecord::DpniCreated {
            dpni,
            container: None
        }
    );
    assert_eq!(names(rows[0]), CREATE_SESSION);
    assert_witnessed(rows[0], &wire.borrow());
    let commands: Vec<[u8; 64]> = rows[0].captures.iter().map(|c| c.command).collect();
    assert_eq!(
        commands,
        [
            BOARD_OPEN,
            under_root_token(BOARD_CREATE),
            under_root_token(BOARD_CLOSE)
        ]
    );
}

// Spec "A verb whose first act fails leaves no journal row": the refused create's session is
// answered, so it consumes seqs, but it journals nothing and leaves nothing in the next row.
#[test]
fn a_refused_create_leaves_no_row_no_residue_and_a_seq_gap() {
    let mut fake = FakeMc::new(State::Populated);
    fake.create_refusals = 1;
    let (mc, journal, wire) = recorded(fake);
    let err = create_wan0(&mc).expect_err("refused by the firmware");
    assert!(matches!(err, Error::McStatus { status: 0x8 }), "{err:?}");
    assert_eq!(journal.borrow().len(), 0);
    let refused = wire.borrow().len();
    // Open, the refused create, and the close all answered.
    assert_eq!(refused, 3);

    create_wan0(&mc).expect("create");
    let journal = journal.borrow();
    let rows: Vec<&JournalEntry> = journal.entries().collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(names(rows[0]), CREATE_SESSION);
    assert_eq!(
        rows[0].captures[0].seq, 3,
        "the refused session's seqs are a gap"
    );
    assert_witnessed(rows[0], &wire.borrow());
}

// Spec "A journaled actuation carries its frames": a read between actuations journals
// nothing and leaks nothing into the next row, but it consumes seqs. The read is the
// flipped family's own, since the census rides dprc on restool here.
#[test]
fn an_observe_between_actuations_journals_nothing_but_consumes_seqs() {
    let (mc, journal, wire) = recorded(FakeMc::new(State::Populated));
    create_wan0(&mc).expect("create");
    mc.dpni_get_link_state(DpniId::new(7)).expect("read");
    let observed = wire.borrow().len();
    assert!(observed > CREATE_SESSION.len(), "the read was carried");

    create_wan0(&mc).expect("create");
    let journal = journal.borrow();
    let rows: Vec<&JournalEntry> = journal.entries().collect();
    assert_eq!(rows.len(), 2);
    for row in &rows {
        assert_eq!(names(row), CREATE_SESSION);
        assert_witnessed(row, &wire.borrow());
    }
    assert_eq!(rows[0].captures[0].seq, 0);
    assert_eq!(
        usize::try_from(rows[1].captures[0].seq).expect("small"),
        observed
    );
}
