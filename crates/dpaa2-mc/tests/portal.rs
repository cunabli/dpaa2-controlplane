//! The shared `McControl` contract suite over the portal backend
//! (mc-portal-backend design D13), plus the portal's own cited guards and its not-carried surface. A fake MC
//! answers each frame from the contract state: answer layouts follow the K2 harvest
//! (`tmp/mc-response-harvest/`, bead dpaa2-controlplane-lah.15.2), and answer values are
//! synthetic, mirroring the restool golden fixtures the same state reads from.

#[macro_use]
mod contract;

use std::collections::HashMap;

use dpaa2_api::contract::McControl;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::model::{DpniId, MacAddr};
use dpaa2_hal::families::dpmac::{GetAttributes as DpmacGetAttributes, GetCounter, GetMacAddr};
use dpaa2_hal::families::dpni::{GetAttributes as DpniGetAttributes, SetPrimaryMac};
use dpaa2_hal::families::dprc::{
    Assign, Connect, CreateDpni, DestroyDpni, GetConnection, GetObj, GetObjCount, SetObjLabel,
};
use dpaa2_hal::{
    Capabilities, Carrier, CommandId, Dpmac, DpmacCounter, Dpni, Dprc, Family, Frame, FslMcSysfs,
    ResponseFrame, TransportRefusal, Verb,
};
use dpaa2_mc::PortalMc;
use dpaa2_mc::portal_judgment::HeldCapabilities;

use contract::State;

/// `*_CMDID_CLOSE`, base 0x800 v1 in every `restool/mc_v10/fsl_*_cmd.h`.
const CLOSE: CommandId = CommandId::v1(0x800);

/// The root dprc token, evidence `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L207`.
const ROOT_TOKEN: u16 = 0x0093;

/// The positive `ENXIO` of the corpus's one refusal shape, `ret=-6` (evidence
/// `V-DPDMUX-4/capture-01-step-1-staging-dry-run@L1373`).
const ENXIO: i32 = 6;

/// One root-container row: type, id, label, and whether it is plugged. Mirrors
/// `tests/fixtures/dprc_show.txt`.
const ROOT_ROWS: [(&str, u32, &str, bool); 8] = [
    ("dpmac", 17, "", true),
    ("dpni", 0, "eth0", true),
    ("dpmac", 3, "", false),
    ("dpmac", 7, "", true),
    ("dpni", 7, "wan0", true),
    ("dpbp", 0, "", true),
    ("dpcon", 0, "", true),
    ("dpmcp", 1, "", true),
];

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
    Dprc,
    Dpmac(u32),
    Dpni,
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
}

impl FakeMc {
    fn new(state: State) -> Self {
        Self {
            state,
            dpni_options: 0,
            sent: Vec::new(),
            open: HashMap::new(),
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
            self.open.insert(ROOT_TOKEN, Opened::Dprc);
            answer = ResponseFrame::new(0, ROOT_TOKEN);
        } else if word == Dpmac::OPEN {
            if matches!(self.state, State::DpmacReadDies) {
                return Err(TransportRefusal::TimedOut);
            }
            let minted = 0x0200 | u16::try_from(id).expect("small id");
            self.open.insert(minted, Opened::Dpmac(id));
            answer = ResponseFrame::new(0, minted);
        } else if word == Dpni::OPEN {
            let minted = 0x0300 | u16::try_from(id).expect("small id");
            self.open.insert(minted, Opened::Dpni);
            answer = ResponseFrame::new(0, minted);
        } else if word == CLOSE {
            assert!(
                self.open.remove(&token).is_some(),
                "close of an unopened token"
            );
        } else if opened == Some(Opened::Dprc) {
            self.dprc(word, &frame, &mut answer)?;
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
        } else if opened == Some(Opened::Dpni) {
            if word == DpniGetAttributes::ID {
                answer.set_param_u32(0, self.dpni_options);
            } else {
                assert_eq!(word, SetPrimaryMac::ID, "unexpected dpni command");
            }
        } else {
            panic!("command {word:?} on unopened token {token:#06x}");
        }
        Ok(answer)
    }
}

impl FakeMc {
    /// A dprc-token command over the root container.
    fn dprc(
        &mut self,
        word: CommandId,
        frame: &Frame,
        answer: &mut ResponseFrame,
    ) -> Result<(), TransportRefusal> {
        if word == GetObjCount::ID {
            answer.set_param_u32(4, u32::try_from(ROOT_ROWS.len()).expect("row count"));
        } else if word == GetObj::ID {
            // `struct dprc_rsp_get_obj` layout, evidence
            // `V-DPDMUX-4/capture-00-selftest@L13`; values per row type from that capture.
            let (obj_type, id, label, plugged) = ROOT_ROWS[frame.param_u32(0) as usize];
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
            let wired = name_at(frame, 8) == "dpmac" && frame.param_u32(0) == 7;
            answer.set_param_u32(24, 0);
            answer.set_param_u32(28, 0);
            put_name(answer, 32, if wired { "dpni" } else { "" });
            answer.set_param_u32(48, if wired { 1 } else { u32::MAX });
        } else if word == CreateDpni::ID {
            if matches!(self.state, State::DpniCreateRefused) {
                return Err(TransportRefusal::Io(std::io::Error::from_raw_os_error(
                    ENXIO,
                )));
            }
            // `struct mc_rsp_create` id at params 0, synthetic dpni.7.
            answer.set_param_u32(0, 7);
        } else {
            assert!(
                [SetObjLabel::ID, Assign::ID, Connect::ID, DestroyDpni::ID].contains(&word),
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
    PortalMc::new(mc, HELD, 1, no_bindings()).with_queues(1)
}

/// The portal realizes each contract state from the fake MC; label stamps are read back
/// from the `SET_OBJ_LABEL` frames sent for a dpni (`struct dprc_cmd_set_obj_label`: id
/// at params 0, label at 8, type at 24).
fn portal_backend() -> contract::Backend<PortalMc<FakeMc>> {
    contract::Backend {
        build: |state| portal(FakeMc::new(state)),
        labels_stamped: |mc| {
            mc.carrier()
                .sent_with(SetObjLabel::ID)
                .filter(|frame| name_at(frame, 24) == "dpni")
                .map(|frame| (DpniId::new(frame.param_u32(0)), name_at(frame, 8)))
                .collect()
        },
    }
}

mod portal_contract {
    use super::portal_backend;
    mc_contract_suite!(portal_backend());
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

#[test]
fn an_uncarried_method_is_the_one_not_carried_refusal() {
    let backend = portal(FakeMc::new(State::Populated));
    let err = backend.read_inventory().expect_err("not carried");
    assert!(
        matches!(
            &err,
            Error::NotCarried {
                method: "read_inventory"
            }
        ),
        "got {err:?}"
    );
    assert_eq!(backend.carrier().sent, []);
}
