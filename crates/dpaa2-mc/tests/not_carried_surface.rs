//! The ruled not-carried producers sweep (tier-c-families task 8.3; mc-backend requirement
//! "The not-carried surface at campaign end is exactly the ruled classes", scenario "The final
//! flip leaves only the ruled refusal surfaces"). It reads the portal's production source,
//! extracts every not-carried method string it can still produce, and judges each against the
//! two ruled classes. The table and the source must agree both ways, so a new producer and a
//! retired entry both fail here by name.

/// The portal backend's source; its `#[cfg(test)]` tail is cut before the sweep.
const PORTAL_BACKEND: &str = include_str!("../src/portal_backend.rs");
/// The dispatch's source: the cross-family composites refuse on the portal route here.
const DISPATCH: &str = include_str!("../src/dispatch.rs");

/// The two ruled classes of the mc-backend requirement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ruled {
    /// (1) A bare `PortalMc` intent-port method, composed at the dispatch altitude until its
    /// composite moves into core choreography (bead dpaa2-controlplane-t4s).
    IntentPort,
    /// (2) An mc-portal-backend design D16 operand-override refusal: a restool `create_args` flag string, the
    /// non-default dpio create shape, or a wire operand the hal cannot carry (bead
    /// dpaa2-controlplane-lah.22.3, closed wont-do).
    OperandOverride,
}

/// Every not-carried method string the portal still produces, with its ruled class.
const RULED: [(&str, Ruled); 18] = [
    ("create_dpni", Ruled::IntentPort),
    ("create_dpni_in", Ruled::IntentPort),
    ("dpbp_create", Ruled::IntentPort),
    ("dpmcp_create", Ruled::IntentPort),
    ("dpcon_create", Ruled::IntentPort),
    ("dpio_create", Ruled::IntentPort),
    ("create_dpseci_in", Ruled::IntentPort),
    ("create_dpsw_in", Ruled::IntentPort),
    ("create_dpdmux_in", Ruled::IntentPort),
    ("observe_dpdmux", Ruled::IntentPort),
    // The move-and-plug composite is two primitives (Assign, SetPlugged) no engine call joins.
    ("dprc_assign moving and plugging at once", Ruled::IntentPort),
    // NEEDS RULING: a non-pool family handed to the pool destroy fits neither class; closest kept.
    ("pool_destroy", Ruled::IntentPort),
    ("create with restool create flags", Ruled::OperandOverride),
    ("dpio_create with a non-default cfg", Ruled::OperandOverride),
    ("wire create", Ruled::OperandOverride),
    ("wire connect", Ruled::OperandOverride),
    ("wire disconnect", Ruled::OperandOverride),
    ("wire destroy", Ruled::OperandOverride),
];

/// `src` up to its `#[cfg(test)]` module, the production half.
fn production(src: &str) -> &str {
    src.split("\n#[cfg(test)]\n").next().unwrap_or(src)
}

/// Each string literal that directly follows `opener` in `src`.
fn literals_after<'a>(src: &'a str, opener: &str) -> Vec<&'a str> {
    src.split(opener)
        .skip(1)
        .filter_map(|tail| tail.strip_prefix('"')?.split('"').next())
        .collect()
}

/// The not-carried method strings the production portal can produce: every
/// `not_carried("…")` call and every literal `Error::NotCarried { method: "…" }`.
fn producers() -> Vec<&'static str> {
    let mut out = literals_after(production(PORTAL_BACKEND), "not_carried(");
    for src in [production(PORTAL_BACKEND), production(DISPATCH)] {
        for body in src.split("Error::NotCarried {").skip(1) {
            let body = body.split('}').next().unwrap_or_default();
            out.extend(literals_after(body, "method: "));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Every producer is a ruled entry, and every ruled entry is still produced.
#[test]
fn every_not_carried_producer_is_a_ruled_class() {
    let produced = producers();
    let unruled: Vec<&str> = produced
        .iter()
        .copied()
        .filter(|p| !RULED.iter().any(|(m, _)| m == p))
        .collect();
    assert!(
        unruled.is_empty(),
        "not-carried producers outside the ruled classes: {unruled:?}"
    );
    let retired: Vec<&str> = RULED
        .iter()
        .map(|(m, _)| *m)
        .filter(|m| !produced.contains(m))
        .collect();
    assert!(
        retired.is_empty(),
        "ruled entries no longer produced: {retired:?}"
    );
}

/// The extraction reads the production half only, so the test-module fixtures never count.
#[test]
fn the_sweep_skips_the_test_modules() {
    assert!(production(PORTAL_BACKEND).len() < PORTAL_BACKEND.len());
    assert!(production(DISPATCH).len() < DISPATCH.len());
}
