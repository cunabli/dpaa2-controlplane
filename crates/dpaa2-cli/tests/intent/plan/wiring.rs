//! The wiring a plan makes: links, switches and shared uplinks, and what each refuses
//! (nested-cli task 3.2).

use std::collections::BTreeMap;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{DpdmuxDetail, DpdmuxIfDetail, DpswIfFace, McControl};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpniId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpdmux::DpdmuxCfg;
use dpaa2_api::families::dpni::DpniCfg;
use dpaa2_api::families::dprc::Options;
use dpaa2_api::families::dpsw::CounterReadout;
use dpaa2_api::intent::compiled::Attributes;
use dpaa2_api::plan::dpdmux::{MuxPlan, MuxStep};
use dpaa2_api::testkit::ref_inventory;
use dpaa2_tools::orchestration::passes::{self, DemuxVerdict};
use dpaa2_tools::orchestration::run::Run;

use super::{compiled, disruptive, document, fresh, intent_file, table};

const LINK: &str = "
[tenant.neta]
dataplane = \"userspace-poll\"
max_cores = 16

[link.l0]
interface_a = \"kernel\"
interface_b = \"neta\"
";

fn label(text: &str) -> ConstructName {
    ConstructName::from(text)
}

/// The child end as population leaves it: neta's container, its link dpni resident.
fn seed_child_end(board: &FakeBackend) -> DpniId {
    let child = board
        .dprc_create(FakeBackend::DEFAULT_ROOT, Options::DEFAULT, &label("neta"))
        .unwrap();
    board
        .create_dpni_in(child, &DpniCfg::defaults(), &label("l0"))
        .unwrap()
}

fn link_board() -> FakeBackend {
    fresh(ref_inventory(16))
}

/// The child end stands; the root end is to be created.
fn child_end() -> FakeBackend {
    let board = link_board();
    seed_child_end(&board);
    board
}

/// Both ends stand; `held` is wired to a foreign dpni.
fn held(end_a: bool) -> FakeBackend {
    let board = link_board();
    let a = board
        .create_dpni(&label("l0"), &DpniCfg::defaults())
        .unwrap();
    let b = seed_child_end(&board);
    let foreign = board
        .create_dpni(&label("foreign"), &DpniCfg::defaults())
        .unwrap();
    let end = if end_a { a } else { b };
    board
        .dprc_connect(
            FakeBackend::DEFAULT_ROOT,
            end,
            ObjectRef::new(Family::Dpni, foreign.into_inner()),
        )
        .unwrap();
    board
}

fn held_a() -> FakeBackend {
    held(true)
}

fn held_b() -> FakeBackend {
    held(false)
}

/// The one row of `changes` whose source is `construct`, doing `action`.
fn from<'a>(
    document: &'a serde_json::Value,
    action: &str,
    construct: &str,
) -> Vec<&'a serde_json::Value> {
    document["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["action"] == action && row["from"]["construct"] == construct)
        .collect()
}

#[test]
fn a_fresh_link_is_one_disruptive_connect_from_the_link() {
    let file = intent_file(LINK);
    let document = document(child_end, &file, &[]);
    let connects = from(&document, "connect", "l0");
    assert_eq!(connects.len(), 1, "{document}");
    assert_eq!(connects[0]["class"], "disruptive");
    assert_eq!(connects[0]["from"]["kind"], "link");
    assert_eq!(connects[0]["object"]["label"], "l0");
    assert_eq!(connects[0]["peer"]["label"], "l0");
    assert_eq!(connects[0]["object"]["tenant"], "kernel");
    assert_eq!(connects[0]["peer"]["tenant"], "neta");
    let stdout = table(child_end, &file, &[]);
    // The two ends share the link's name, so each is written with its tenant.
    assert!(
        stdout.contains("  connect  kernel:dpni/l0      1  neta:dpni/l0  "),
        "{stdout}"
    );
    snapshot!("fresh_link_table", stdout);
}

#[test]
fn a_held_link_end_is_refused_with_its_code() {
    let file = intent_file(LINK);
    for board in [held_a as fn() -> FakeBackend, held_b] {
        let document = document(board, &file, &[]);
        let refused = &document["refused"][0];
        assert_eq!(refused["code"], "E0410");
        assert_eq!(refused["refusal"]["kind"], "held_link_end");
        assert_eq!(refused["object"]["family"], "dpni");
    }
    snapshot!("held_link_end_table", table(held_a, &file, &[]));
    snapshot!("held_link_b_end_table", table(held_b, &file, &[]));
}

const SWITCHED: &str = "
[port.lan0]
dpmac = \"dpmac.7\"
rate = 10000
tenant = \"kernel\"

[port.lan1]
dpmac = \"dpmac.9\"
rate = 10000
tenant = \"kernel\"

[fabric.lan]
switching = \"hardware\"
forwarded_by = \"kernel\"
members = [\"lan0\", \"lan1\"]
mac_table_size = 256
";

fn one_cpu() -> FakeBackend {
    fresh(ref_inventory(1))
}

#[test]
fn a_fresh_switched_domain_creates_its_switch() {
    let file = intent_file(SWITCHED);
    let document = document(one_cpu, &file, &[]);
    let creates = from(&document, "create", "lan");
    let switch = creates
        .iter()
        .find(|row| row["object"]["family"] == "dpsw")
        .unwrap();
    assert_eq!(switch["class"], "disruptive");
    assert_eq!(switch["from"]["kind"], "fabric");
    let dpsw = document["objects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|object| object["family"] == "dpsw")
        .unwrap();
    assert_eq!(dpsw["settings"]["max_fdb_entries"], 512);
    let stdout = table(one_cpu, &file, &[]);
    snapshot!("switched_domain_table", stdout);
    let (_, stdout, _) = super::plan_with(one_cpu, "json", &file, &[]);
    snapshot!("switched_domain_json", stdout);
}

pub const SHARED_UPLINK: &str = "
[tenant.vpp]
dataplane = \"userspace-poll\"
max_cores = 16

[port.p7]
dpmac = \"dpmac.7\"
rate = 10000
tenant = \"kernel\"

[shared_uplink.up0]
steered_by = \"kernel\"
uplink = \"p7\"
consumers = [\"kernel\", \"vpp\"]
";

#[test]
fn a_fresh_board_creates_the_root_consumer_and_the_demux_waits() {
    let file = intent_file(SHARED_UPLINK);
    let document = document(one_cpu, &file, &[]);
    let consumers = from(&document, "create", "up0");
    assert!(
        consumers
            .iter()
            .any(|row| row["object"]["family"] == "dpni"),
        "{document}"
    );
    let waiting = document["unchanged"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["object"]["family"] == "dpdmux")
        .unwrap();
    assert_eq!(waiting["state"], "pending");
    snapshot!(
        "shared_uplink_fresh_board_table",
        table(one_cpu, &file, &[])
    );
}

/// The shared uplink's containers, pools, children and links brought up; the demux not yet.
fn demux_due() -> FakeBackend {
    let board = one_cpu();
    let plan = compiled(&board, SHARED_UPLINK).plan;
    passes::converge_containers(
        &plan,
        &Run::new(&board, &board, FakeBackend::DEFAULT_ROOT),
        disruptive(),
    )
    .unwrap();
    passes::converge_pools(
        &plan,
        &Run::new(&board, &board, FakeBackend::DEFAULT_ROOT),
        disruptive(),
        passes::PoolPass::Grow,
    )
    .unwrap();
    passes::converge_population(
        &plan,
        &Run::new(&board, &board, FakeBackend::DEFAULT_ROOT),
        disruptive(),
    )
    .unwrap();
    passes::converge_links(
        &plan,
        &Run::new(&board, &board, FakeBackend::DEFAULT_ROOT),
        disruptive(),
    )
    .unwrap();
    board
}

#[test]
fn a_due_demux_is_one_row_per_step() {
    let file = intent_file(SHARED_UPLINK);
    let document = document(demux_due, &file, &[]);
    let steps = from(&document, "connect", "up0");
    assert!(
        steps
            .iter()
            .any(|row| row["object"]["interface"] == 0 && row["peer"]["family"] == "dpmac"),
        "{document}"
    );
    assert!(steps.iter().any(|row| row["object"]["interface"] == 1));
    let dpdmux = document["objects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|object| object["family"] == "dpdmux")
        .unwrap();
    let keys: Vec<&str> = dpdmux["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|input| input["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["dpdmux-num-ifs"]);
    let stdout = table(demux_due, &file, &[]);
    snapshot!("shared_uplink_table", stdout);
    let (_, stdout, _) = super::plan_with(demux_due, "json", &file, &[]);
    snapshot!("shared_uplink_json", stdout);
}

/// The demux of a due board, made, with the detail `read` gives for its planned peers.
fn demux_made(read: fn(&DpdmuxCfg, &BTreeMap<u32, ObjectRef>) -> DpdmuxDetail) -> FakeBackend {
    let board = demux_due();
    let plan = compiled(&board, SHARED_UPLINK).plan;
    let mut peers = BTreeMap::new();
    for work in
        passes::plan_demuxes(&plan, &Run::new(&board, &board, FakeBackend::DEFAULT_ROOT)).unwrap()
    {
        if let DemuxVerdict::Judged {
            plan: MuxPlan::Steps(steps),
            ..
        } = work.verdict
        {
            for step in steps {
                match step {
                    MuxStep::ConnectUplink { dpmac } => peers.insert(0, dpmac),
                    MuxStep::ConnectDownlink { ifx, dpni } => peers.insert(ifx, dpni),
                    _ => None,
                };
            }
        }
    }
    let cfg = plan
        .objects
        .iter()
        .find_map(|object| match object.attributes() {
            Attributes::Dpdmux { cfg } => Some(*cfg),
            _ => None,
        })
        .unwrap();
    let demux = board.create_dpdmux_in(None, &cfg, &label("up0")).unwrap();
    board.with_dpdmux_detail(demux, read(&cfg, &peers))
}

/// A detail read in full, each interface facing `peers`.
fn read_back(cfg: &DpdmuxCfg, peers: &BTreeMap<u32, ObjectRef>) -> DpdmuxDetail {
    DpdmuxDetail {
        id: Some(0),
        plugged: Some(true),
        options: None,
        method: Some(cfg.method),
        manip: None,
        num_ifs: Some(cfg.num_ifs),
        default_if: Some(cfg.default_if),
        mem_size: None,
        max_dmat_entries: None,
        max_mc_groups: None,
        max_vlan_ids: None,
        custom_key_size: None,
        ifaces: (0..=cfg.num_ifs)
            .map(|ifx| {
                let face = peers.get(&ifx).map_or(DpswIfFace::Disconnected, |&peer| {
                    DpswIfFace::Connected(peer)
                });
                let read = DpdmuxIfDetail {
                    face,
                    link: None,
                    max_frame_length: None,
                    counters: CounterReadout::new(vec![]),
                };
                (ifx, read)
            })
            .collect(),
    }
}

fn converged_demux() -> FakeBackend {
    demux_made(read_back)
}

/// The demux reads back with one more interface than the intent derives.
fn drifted_demux() -> FakeBackend {
    demux_made(|cfg, peers| {
        let mut detail = read_back(cfg, peers);
        detail.num_ifs = Some(cfg.num_ifs + 1);
        detail.ifaces.insert(
            cfg.num_ifs + 1,
            DpdmuxIfDetail {
                face: DpswIfFace::Disconnected,
                link: None,
                max_frame_length: None,
                counters: CounterReadout::new(vec![]),
            },
        );
        detail
    })
}

/// The demux reads back without its method.
pub fn unreadable_demux() -> FakeBackend {
    demux_made(|cfg, peers| DpdmuxDetail {
        method: None,
        ..read_back(cfg, peers)
    })
}

/// The shared uplink's demux entry in `unchanged`.
fn demux_left(document: &serde_json::Value) -> Option<&serde_json::Value> {
    document["unchanged"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["object"]["family"] == "dpdmux")
}

fn no_demux_row(document: &serde_json::Value) -> bool {
    document["changes"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row["from"]["kind"] != "shared_uplink")
}

#[test]
fn a_converged_demux_plans_nothing() {
    let file = intent_file(SHARED_UPLINK);
    let document = document(converged_demux, &file, &[]);
    assert!(no_demux_row(&document), "{document}");
    assert_eq!(demux_left(&document).unwrap()["state"], "converged");
}

#[test]
fn a_drifted_demux_is_refused_with_its_code() {
    let file = intent_file(SHARED_UPLINK);
    let document = document(drifted_demux, &file, &[]);
    assert!(no_demux_row(&document), "{document}");
    let refused = &document["refused"][0];
    assert_eq!(refused["code"], "E0412");
    assert_eq!(refused["refusal"]["kind"], "immutable_drift");
    snapshot!(
        "shared_uplink_drift_refused_table",
        table(drifted_demux, &file, &[])
    );
}

#[test]
fn an_unreadable_demux_judges_nothing() {
    let file = intent_file(SHARED_UPLINK);
    let document = document(unreadable_demux, &file, &[]);
    assert!(no_demux_row(&document), "{document}");
    assert_eq!(demux_left(&document).unwrap()["state"], "unobservable");
}
