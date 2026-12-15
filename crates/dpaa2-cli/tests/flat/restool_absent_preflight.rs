//! Offline preflight of board suite V-HAL-1, the restool-absent acceptance
//! (tier-c-families task 8.3; mc-backend scenario "The engine runs with no restool binary"; rulings R-8.3-1..3
//! on bead dpaa2-controlplane-lvt1.21). It pins the operand's derived counts and its
//! no-staging admission, replays the cycle over the hardware-free `FakeBackend` so every step
//! grep is re-derived from the shipped renderers, pins the `--allow disruptive` decision to
//! the plan's headline class, replays the suite's own `tap_verdict` over execve fixtures, and
//! pins the hide/restore structure. The board-wide vacuity lint (`tests/suite_vacuity.rs`)
//! re-reads this file's consts.

use crate::vacuity;

use std::process::Command;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::Ceiling;
use dpaa2_api::families::dpio::derived_seats;
use dpaa2_api::families::pool_lifecycle::{PoolFamily, derived_requirement};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::intent::refuse::Compiled;
use dpaa2_api::plan::Class;
use dpaa2_api::testkit::ref_inventory;
use dpaa2_cli::render;
use dpaa2_tools::Gate;
use dpaa2_tools::engine::{self, ContainerOutcome, ConvergeConfig, PruneOutcome};

/// The suite under preflight.
const SUITE: &str = include_str!("../../../../models/board/V-HAL-1/V-HAL-1.sh");

/// The suite's operand (ruling R-8.3-2).
const INTENT: &str = include_str!("../../../../models/board/V-HAL-1/intent.toml");

/// Step 2: a child-only intent leaves the root pool at hitless (`render_pool_drift`).
const ROOT_HITLESS: &str = "root pool convergence (3 famil(ies) + dpio seats) [headline: hitless]:";
/// Step 2: the fresh-board container plan (`render_container_convergence`).
const CHILD_PLANNED: &str = "  hal [diverged: [Missing]] 1 step(s) [headline: disruptive]";
/// Step 4: the converged child population (`render_population`); `bound=` is judged on sysfs.
const CHILD_CONVERGED: &str = " converged [headline: hitless] bound=";
/// Step 4: the child dpni arity line (`render_population`).
const DPNI_PRESENT: &str = "    dpni present=1/1 connected=1/1";
/// Step 6: the teardown's prune header and container destroy (`render_prune`).
const PRUNE_ONE: &str =
    "prune (1 candidate(s), 0 report-only) [double gate: --prune --allow disruptive]:";
const PRUNE_DESTROY: &str = "    [disruptive] Destroy";
/// Step 7: a child dprc in the closing census's added set, a surviving container.
const CHILD_DPRC: &str = "^dprc[.]";

/// The suite's step greps, each re-derived below from a shipped renderer.
const PREFLIGHT_GREPS: [(u32, &str); 7] = [
    (2, ROOT_HITLESS),
    (2, CHILD_PLANNED),
    (4, CHILD_CONVERGED),
    (4, DPNI_PRESENT),
    (6, PRUNE_ONE),
    (6, PRUNE_DESTROY),
    (7, CHILD_DPRC),
];

const CPUS: u32 = 16;

fn compile_on(mc: &FakeBackend, toml: &str) -> Compiled {
    let intent = dpaa2_config::parse_str(toml).expect("the operand parses");
    match dpaa2_tools::ensure_gate(mc, intent).expect("the fake reads") {
        Gate::Admitted(_intent, compiled) => compiled,
        Gate::Refused(refusal) => panic!(
            "compile and admission pass:\n{}",
            render::render_gate_refusal(&refusal)
        ),
    }
}

fn disruptive(prune: bool) -> ConvergeConfig {
    ConvergeConfig {
        allow: Class::Disruptive,
        prune,
        ..ConvergeConfig::default()
    }
}

/// The greps of `step` that `text` carries, `grep -F` semantics.
fn hits(step: u32, text: &str) -> Vec<&'static str> {
    PREFLIGHT_GREPS
        .iter()
        .filter(|(s, p)| *s == step && text.contains(p))
        .map(|(_, p)| *p)
        .collect()
}

fn greps(step: u32) -> Vec<&'static str> {
    PREFLIGHT_GREPS
        .iter()
        .filter(|(s, _)| *s == step)
        .map(|(_, p)| *p)
        .collect()
}

/// The child derives T = 3 (10G: 1 main + 2 workers) and the root derives nothing, so the
/// cycle needs no root-pool grow (ruling R-8.3-2).
#[test]
fn the_operand_derives_a_small_child_and_no_root_pool() {
    let c = compile_on(
        &FakeBackend::new().with_inventory(ref_inventory(CPUS)),
        INTENT,
    );
    let req = |container: &Container, family| derived_requirement(&c.plan, container, family);
    let child = Container::Child("hal".into());
    assert_eq!(req(&child, PoolFamily::Dpbp), 2);
    assert_eq!(req(&child, PoolFamily::Dpmcp), 1);
    assert_eq!(req(&child, PoolFamily::Dpcon), 3);
    assert_eq!(derived_seats(&c.plan, &child), 6);
    for family in [PoolFamily::Dpbp, PoolFamily::Dpmcp, PoolFamily::Dpcon] {
        assert_eq!(req(&Container::Root, family), 0, "{family:?}");
    }
    assert_eq!(derived_seats(&c.plan, &Container::Root), 0);
}

/// Admission admits on the recorded reference snapshot with no staged spare: the draw rides
/// the MC-global rows only, far under V-MVP-1 rev 7's recorded free (bp 62, dpcon 96).
#[test]
fn admission_admits_the_unstaged_reference_board() {
    let mut inventory = ref_inventory(CPUS);
    inventory
        .ceilings
        .insert(Family::Dpbp, Ceiling::Counted(62));
    inventory
        .ceilings
        .insert(Family::Dpcon, Ceiling::Counted(96));
    let mc = FakeBackend::new().with_inventory(inventory);
    let c = compile_on(&mc, INTENT);
    let (admission, _, _) = engine::plan_admission(&c.plan, &mc).expect("admission judges");
    assert!(admission.verdict.is_ok(), "{:?}", admission.verdict);
    assert!(
        admission.draw.pool.values().all(|d| *d == 0),
        "no census draw"
    );
    assert_eq!(admission.draw.global.get(&Family::Dpbp), Some(&2));
    assert_eq!(admission.draw.global.get(&Family::Dpcon), Some(&3));
    let table = render::render_admission(&admission);
    assert!(
        !table.contains("[refused]"),
        "the step-2 gate stays clear:\n{table}"
    );
}

/// The cycle replayed on the fake: the dry-run, status and teardown renders carry every step
/// grep, and the child create is disruptive, so a hitless ensure refuses and the suite's
/// converge opens `--allow disruptive`.
#[test]
fn the_cycle_renders_every_step_grep_and_needs_allow_disruptive() {
    let mc = FakeBackend::new().with_inventory(ref_inventory(CPUS));
    let c = compile_on(&mc, INTENT);

    let (_, drift, _) = engine::plan_admission(&c.plan, &mc).expect("admission judges");
    let containers = engine::plan_containers(&c.plan, &mc).expect("plan containers");
    let dry_run = render::render_pool_drift(&c.plan, &drift)
        + &render::render_container_convergence(&c.plan, &containers);
    assert_eq!(hits(2, &dry_run), greps(2), "{dry_run}");
    assert_eq!(containers[0].plan.headline(), Class::Disruptive);
    assert!(matches!(
        engine::converge_containers(&c.plan, &mc, ConvergeConfig::default()),
        Ok(ContainerOutcome::DisruptionRefused { .. })
    ));
    assert!(SUITE.contains(
        "run 3 \"$DPAA2CTL\" --config \"$INTENT\" ensure --no-link --allow disruptive\n"
    ));

    engine::converge_containers(&c.plan, &mc, disruptive(false)).expect("converge containers");
    engine::converge_population(&c.plan, &mc, &mc, disruptive(false)).expect("populate");
    let population = engine::plan_population(&c.plan, &mc, &mc).expect("plan population");
    let status = render::render_population(&population);
    assert_eq!(hits(4, &status), greps(4), "{status}");

    let empty = compile_on(&mc, "[intent]\nschema = 1\n");
    let PruneOutcome::Pruned { items } =
        engine::prune_containers(&empty.plan, &mc, &mc, disruptive(true)).expect("prune")
    else {
        panic!("the empty intent prunes the hal child");
    };
    let teardown = render::render_prune(&items);
    assert_eq!(hits(6, &teardown), greps(6), "{teardown}");
    assert!(SUITE.contains("ensure --prune --allow disruptive --no-link\n"));
}

/// The step-7 survivor grep reads a `ls` row of the added set: a leftover child dprc hits,
/// the grow-only residue the root takes back does not.
#[test]
fn the_closing_census_grep_finds_only_a_surviving_container() {
    let survivor = |added: &str| added.lines().any(|l| l.starts_with("dprc."));
    assert_eq!(CHILD_DPRC, "^dprc[.]");
    assert!(survivor("dpbp.9\ndprc.2\n"));
    assert!(!survivor("dpbp.9\ndpcon.40\ndpio.17\n"));
}

/// Runs the suite's own `tap_verdict` over `capture`; returns its line and exit success.
fn tap_verdict(capture: &str) -> (String, bool) {
    let start = SUITE
        .find("tap_verdict() {")
        .expect("the suite defines tap_verdict");
    let end = start + SUITE[start..].find("\n}\n").expect("the function closes") + 3;
    let out = Command::new("sh")
        .arg("-c")
        .arg(format!("{}tap_verdict \"$1\"", &SUITE[start..end]))
        .arg("sh")
        .arg(capture)
        .output()
        .expect("sh runs");
    let line = String::from_utf8(out.stdout).expect("utf-8");
    (line.trim_end().to_owned(), out.status.success())
}

fn fixture(name: &str) -> String {
    format!("{}/tests/flat/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// A file of the banked rev1 record (models/board/V-HAL-1/record/).
fn banked(name: &str) -> String {
    format!(
        "{}/../../models/board/V-HAL-1/record/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// Repo rule 6, the twin-side re-derivation (tier-c-families task 8.3): the suite's own
/// `tap_verdict` re-judges the banked rev1 capture and must reach the PASS the board printed,
/// never trusting the banked verdict line alone; and the banked census pair is byte-identical.
#[test]
fn the_banked_rev1_record_re_derives_its_pass() {
    let pass = "PASS tap: no restool spawn in the window";
    assert_eq!(
        tap_verdict(&banked("execve-tap.txt")),
        (pass.to_owned(), true)
    );
    let printed = std::fs::read_to_string(banked("tap-verdict.txt")).expect("banked verdict");
    assert_eq!(printed.trim_end(), pass);
    let census = |n: &str| std::fs::read(banked(n)).expect("banked census");
    assert_eq!(census("step-0-out.txt"), census("step-7-out.txt"));
}

/// A restool exec, even a failed PATH probe, fails; dpaa2ctl-only passes, the hidden rename
/// path included; an empty capture fails, since a tap that saw nothing proves nothing.
#[test]
fn the_tap_verdict_judges_the_fixtures() {
    assert_eq!(
        tap_verdict(&fixture("execve-tap-restool-exec.txt")),
        ("FAIL tap: a restool exec in the window".to_owned(), false)
    );
    assert_eq!(
        tap_verdict(&fixture("execve-tap-clean.txt")),
        ("PASS tap: no restool spawn in the window".to_owned(), true)
    );
    assert_eq!(
        tap_verdict("/dev/null"),
        (
            "FAIL tap: no dpaa2ctl exec captured; the tap saw nothing".to_owned(),
            false
        )
    );
}

/// The hide precedes the tap, the tap precedes the cycle, and the EXIT trap restores the
/// binary before anything else.
#[test]
fn the_hide_and_restore_order_holds() {
    let at = |needle: &str| SUITE.find(needle).unwrap_or_else(|| panic!("{needle:?}"));
    let hide = at("mv \"$RESTOOL_BIN\" \"$RESTOOL_BIN.v-hal-1-hidden\"");
    let tap = at("\"$BPFTRACE\" -e 'tracepoint:syscalls:sys_enter_execve");
    assert!(
        hide < tap && tap < at("run 2 "),
        "hide, then tap, then the cycle"
    );
    assert!(
        at("run 1 ") < hide,
        "the pre-suite census runs before the hide"
    );
    let body = &SUITE[at("on_exit() {\n")..];
    let first = body.lines().nth(1).expect("the trap body");
    assert!(
        first.contains("[ -e \"$RESTOOL_BIN.v-hal-1-hidden\" ]")
            && body
                .lines()
                .nth(2)
                .is_some_and(|l| l.contains("mv \"$RESTOOL_BIN.v-hal-1-hidden\" \"$RESTOOL_BIN\"")),
        "the trap restores first: {first:?}"
    );
    assert!(SUITE.contains("\ntrap on_exit EXIT\n"));
}

/// No line runs restool: outside comments and quoted text, the name appears only in
/// `command -v`, and every line naming it carries the suite's self-check tag.
#[test]
fn the_suite_runs_restool_nowhere() {
    for line in SUITE.lines().filter(|l| !l.trim_start().starts_with('#')) {
        if !line.contains("restool") {
            continue;
        }
        assert!(line.contains("restool-self-check"), "untagged: {line:?}");
        let code = line.split(" # ").next().unwrap_or(line);
        let mut bare = String::new();
        let mut quote = None;
        for ch in code.chars() {
            match quote {
                Some(q) if ch == q => quote = None,
                Some(_) => {}
                None if ch == '\'' || ch == '"' => quote = Some(ch),
                None => bare.push(ch),
            }
        }
        assert_eq!(
            bare.matches("restool").count(),
            bare.matches("command -v restool").count(),
            "restool in command position: {line:?}"
        );
    }
}

/// The suite's greps and the Rust side close the loop (models/board/README.md "Sitting
/// vacuity").
#[test]
fn every_suite_grep_is_preflighted() {
    let refusals = vacuity::refusals(SUITE, &PREFLIGHT_GREPS, &[]);
    assert!(refusals.is_empty(), "{}", refusals.join("\n"));
}
