//! V-MVP-1 rev-7 offline replay: the banked verdict re-derives from its raw
//! record, board-free (portal-evidence-hardening design D7; bead
//! dpaa2-controlplane-ova.4; CLAUDE.md rule 6).
//!
//! The fixture under `tests/fixtures/V-MVP-1-rev7/` is a byte-identical copy of
//! the sitting's `results/V-MVP-1-rev7` record, which is gitignored and archived
//! in the mc-portal campaign tarball. Each check the hand-authored
//! `models/board/V-MVP-1/V-MVP-1.sh` judged is re-derived from that record,
//! resolving dynamic object ids from the captures as the script did, and the
//! count is compared against the banked `VERDICTS.json` entry.

use std::path::PathBuf;

use dpaa2_verify::board::verdict::{fnv1a64, parse_index};

fn repo_path(rel: &str) -> PathBuf {
    PathBuf::from(format!("{}/../../{rel}", env!("CARGO_MANIFEST_DIR")))
}

fn read_repo(rel: &str) -> String {
    let p = repo_path(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

/// One record file; a missing file reads empty, as the script's
/// `2>/dev/null` greps do.
fn rec(name: &str) -> String {
    let p = PathBuf::from(format!(
        "{}/tests/fixtures/V-MVP-1-rev7/{name}",
        env!("CARGO_MANIFEST_DIR")
    ));
    std::fs::read_to_string(p).unwrap_or_default()
}

fn exit_of(n: u32) -> String {
    rec(&format!("step-{n}-exit.txt")).trim().to_owned()
}

/// Step `n`'s stdout and stderr, the two files `expect_out`/`expect_line` grep.
fn out_err(n: u32) -> String {
    rec(&format!("step-{n}-out.txt")) + &rec(&format!("step-{n}-err.txt"))
}

/// The value after `prefix` on a `tee`'d one-line capture, `None` for `<none>`.
fn teed(name: &str, prefix: &str) -> Option<String> {
    let text = rec(name);
    let value = text.trim().strip_prefix(prefix)?.trim().to_owned();
    (!value.is_empty() && value != "<none>").then_some(value)
}

/// Rows of a `dprc show` capture whose first field starts `fam.` (the
/// script's `count_family`).
fn count_family(name: &str, fam: &str) -> usize {
    let prefix = format!("{fam}.");
    rec(name)
        .lines()
        .filter(|l| {
            l.split_whitespace()
                .next()
                .is_some_and(|f| f.starts_with(&prefix))
        })
        .count()
}

/// Whether a `dprc show` capture lists `id` as an object row. Splitting on any
/// whitespace tolerates the tab-delimited rows the script's space-delimited
/// greps missed (models/board/README.md V-MVP-1 offline replay note).
fn lists(name: &str, id: &str) -> bool {
    rec(name)
        .lines()
        .any(|l| l.split_whitespace().next() == Some(id))
}

/// `true` when `s` is one or more ASCII digits.
fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// The root census row regex
/// `^  <Fam> observed managed=[0-9]+/[0-9]+ required=<n> \[hitless\] create=0 destroy=0 prune=0`.
fn census_line(text: &str, fam: &str, required: u32) -> bool {
    let head = format!("  {fam} observed managed=");
    let tail = format!("required={required} [hitless] create=0 destroy=0 prune=0");
    text.lines().any(|l| {
        let Some(rest) = l.strip_prefix(&head) else {
            return false;
        };
        let Some((counts, after)) = rest.split_once(' ') else {
            return false;
        };
        counts
            .split_once('/')
            .is_some_and(|(a, b)| digits(a) && digits(b))
            && after.starts_with(&tail)
    })
}

/// The residue row regex
/// `^    reboot-required: Dpcon pool: observed [0-9]+ exceed the required 32 `.
fn dpcon_reboot_required(text: &str) -> bool {
    text.lines().any(|l| {
        l.strip_prefix("    reboot-required: Dpcon pool: observed ")
            .and_then(|r| r.split_once(' '))
            .is_some_and(|(n, after)| digits(n) && after.starts_with("exceed the required 32 "))
    })
}

/// The step-1 precondition gate: `[refused]` rows inside the dry-run's
/// `admission (` block.
fn refused_admission_rows(text: &str) -> Vec<&str> {
    let mut inside = false;
    let mut rows = Vec::new();
    for line in text.lines() {
        if line.starts_with("admission (") {
            inside = true;
            continue;
        }
        if inside && !line.starts_with("  ") {
            inside = false;
        }
        if inside && line.ends_with("[refused]") {
            rows.push(line);
        }
    }
    rows
}

#[test]
#[allow(clippy::too_many_lines)] // one check per judged script line keeps the 1:1 audit readable
fn the_rev7_raw_record_rederives_the_banked_verdict() {
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut check = |label: &str, ok: bool| checks.push((label.to_owned(), ok));
    let zero = |n: u32| exit_of(n) == "0";
    let has = |n: u32, needle: &str| out_err(n).contains(needle);

    check("step 0: pre-suite census exits zero", zero(0));

    check("step 1: dry-run exits zero", zero(1));
    check(
        "step 1: root pool convergence block",
        has(1, "root pool convergence"),
    );
    check(
        "step 1: router child population block",
        has(1, "child population"),
    );
    // The gate is a skip, not a PASS line: a clear gate lets the 41 checks run.
    assert_eq!(
        refused_admission_rows(&rec("step-1-out.txt")),
        Vec::<&str>::new()
    );
    assert_eq!(rec("step-1-precondition.txt"), "");

    check("step 2: hitless ensure refuses", !zero(2));
    check(
        "step 2: refusal names the root pool grow",
        has(2, "refused: root pool grow is"),
    );

    check("step 3: converging ensure exits zero", zero(3));
    let child = teed("step-3-child.txt", "child dprc:");
    let probed_child = rec("step-3-show-dprc1.txt").lines().find_map(|l| {
        let mut f = l.split_whitespace();
        let id = f.next().filter(|id| id.starts_with("dprc."))?;
        (f.next() == Some("router")).then(|| id.to_owned())
    });
    assert_eq!(
        child, probed_child,
        "step-3 child id disagrees with its probe"
    );
    check("step 3: router child container exists", child.is_some());

    let kern = teed("step-4-kern-dpni.txt", "kernel dpni on dpmac.7:");
    check("step 4: kernel dpni on dpmac.7 exists", kern.is_some());
    let netdev = teed("step-4-netdev.txt", "netdev:");
    if let Some(dpni) = &kern {
        // The sysfs driver link was read live and not captured; the
        // dpaa2-eth probe line in the run's dmesg window witnesses the bind.
        let probe = format!("fsl_dpaa2_eth {dpni}: Probed interface ");
        check(
            "step 4: kernel dpni bound to dpaa2-eth",
            rec("dmesg.txt").contains(&probe),
        );
        check("step 4: kernel dpni exposes a netdev", netdev.is_some());
        if netdev.is_some() {
            check(
                "step 4: carrier and restool link read-back agree",
                rec("step-4-link.txt").starts_with("carrier=1 dpni-link-status=1 "),
            );
        }
    }

    if child.is_some() {
        check(
            "step 5: child is vfio-fsl-mc bound",
            rec("step-5-driver.txt").trim_end().ends_with("vfio-fsl-mc"),
        );
        for (fam, want) in [
            ("dpni", 1),
            ("dpio", 12),
            ("dpcon", 6),
            ("dpbp", 2),
            ("dpmcp", 1),
        ] {
            check(
                &format!("step 5: child holds {want} {fam}"),
                count_family("step-5-show-child.txt", fam) == want,
            );
        }
    }

    check("step 6: converged dry-run exits zero", zero(6));
    check(
        "step 6: zero planned transitions",
        has(6, "0 planned transition(s)"),
    );
    check("step 7: second ensure exits zero", zero(7));

    let stray = rec("step-8-stray.txt").trim().to_owned();
    let foreign = rec("step-8-foreign.txt").trim().to_owned();
    check("step 8: labeled foreign dpbp created", !stray.is_empty());
    check("step 8: bare foreign dpbp created", !foreign.is_empty());
    check("step 8: pruning ensure exits zero", zero(8));
    check("step 8: labeled foreign pruned (info refuses)", !zero(9));
    check("step 14: bare foreign survives the ensure", zero(14));
    check("step 12: post-heal dry-run exits zero", zero(12));
    check(
        "step 12: root dpbp converged to 2",
        census_line(&out_err(12), "Dpbp", 2),
    );

    check("step 10: highwater ensure exits zero", zero(10));
    check("step 13: post-highwater dry-run exits zero", zero(13));
    check(
        "step 13: dpcon surplus renders reboot-required",
        dpcon_reboot_required(&out_err(13)),
    );
    check(
        "step 13: dpcon surplus not reclaimed",
        census_line(&out_err(13), "Dpcon", 32),
    );
    check("step 15: plain ensure exits zero", zero(15));
    check(
        "step 15: typed dpcon residue",
        has(15, "residue: Dpcon pool:"),
    );

    check("step 11: empty-intent ensure exits zero", zero(11));
    for needle in [
        "residue: Dpcon pool:",
        "residue: Dpmcp pool:",
        "residue: Dpbp pool:",
        "dpio seats:",
    ] {
        check(
            &format!("step 11: teardown reports {needle}"),
            has(11, needle),
        );
    }
    if let Some(dpni) = &kern {
        // The sysfs device was read live; its fsl-mc object leaving the root
        // listing is the captured witness.
        check(
            "step 10: kernel dpni gone",
            !lists("step-10-show-dprc1.txt", dpni),
        );
    }
    if let Some(id) = &child {
        check(
            "step 10: router child gone",
            !lists("step-10-show-dprc1.txt", id),
        );
    }

    let failed: Vec<&str> = checks
        .iter()
        .filter(|(_, ok)| !ok)
        .map(|(l, _)| l.as_str())
        .collect();
    assert_eq!(failed, Vec::<&str>::new());
    assert_eq!(checks.len(), 41);

    // Tab-tolerant re-derivation of the two greps the replay note names: the
    // step-9 RECORD line and the step-10 child-gone check.
    assert!(lists("step-9-show-dprc1.txt", "dpbp.0"));
    assert!(lists("step-9-show-dprc1-after.txt", "dpbp.0"));
    assert_eq!(child.as_deref(), Some("dprc.2"));
    assert_eq!(kern.as_deref(), Some("dpni.1"));
    assert!(lists("step-3-show-dprc1.txt", "dprc.2"));
    assert!(lists("step-3-show-dprc1.txt", "dpni.1"));

    // Twin side: the banked entry agrees with the re-derived count and pins
    // the committed suite text.
    let index = parse_index(&read_repo("models/board/VERDICTS.json")).expect("parse VERDICTS.json");
    let banked = &index["V-MVP-1"]["V-MVP-1-rev7"];
    assert!(banked.pass);
    assert_eq!(banked.steps, "41/41");
    assert_eq!(banked.revision, 7);
    assert_eq!(banked.date, "2026-11-28");
    let script = read_repo("models/board/V-MVP-1/V-MVP-1.sh");
    assert_eq!(
        fnv1a64(&script).strip_prefix("fnv1a64:"),
        banked.source_hash.strip_prefix("fnv1a64:")
    );
}
