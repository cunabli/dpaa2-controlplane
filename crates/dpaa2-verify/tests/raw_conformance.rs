//! The raw-surface MBT-conformance CI rung (task 3.3e, bead gqf.48): every frozen
//! raw trace serializes to a TOML document on the real `dpaa2-config` surface, feeds
//! through `parse_str`, and the Rust verdict is asserted to agree with the model's
//! own frozen `parse` — the mechanism that catches a clause the model has and
//! `parse.rs` forgot, or vice versa (the gqf.39/gqf.40 bug class). The model is the
//! oracle; a regenerated trace whose model verdict no longer matches what `parse_str`
//! derives fails here loudly. Regenerate with `pnpm model:freeze-raw`.
//!
//! Coverage is asserted over the corpus, not by hand: the union of near-miss kinds
//! the frozen model verdicts carry must cover every dimension the dirty alphabet
//! reaches. A missing kind — an unpaired near-miss — is the gqf.39 hole shape and
//! fails the harness. Three traces carry a non-empty shared uplink: accepted and
//! its three unresolved refusals (bead dpaa2-controlplane-dla.4).

use std::collections::BTreeSet;

use dpaa2_api::core::types::NameError;
use dpaa2_api::intent::refuse::Referrer;
use dpaa2_config::{ParseRefusal, TenantReferrer, parse_str, parse_str_typed};
use dpaa2_verify::intent::lint::sum_type_variants;
use dpaa2_verify::intent::raw_itf::{
    Kind, ModelVerdict, RawRefusal, kinds, normalize, parse_raw_case, to_toml,
};

/// Every committed raw trace under `models/traces/intent/` (freeze names, sans suffix).
const TRACES: &[&str] = &[
    "rawAcceptedTrace",
    "rawReservedKernelTrace",
    "rawDuplicateNameTrace",
    "rawSelfLoopTrace",
    "rawUnresolvedMemberTrace",
    "rawUnknownFamilyTrace",
    "rawDanglingTenantTrace",
    "rawPoolContradictionTrace",
    "rawDirtyMixTrace",
    "rawRenamedFromDeclaredTrace",
    "rawRenameSwapTrace",
    "rawSharedUplinkAcceptedTrace",
    "rawSteeringTenantUnresolvedTrace",
    "rawUplinkAndConsumerUnresolvedTrace",
];

/// Every near-miss dimension the corpus must exercise (the task 3.3e list): reserved
/// kernel, duplicate name, self-loop link, unresolved member, unknown family, dangling
/// tenant reference (`TenantAbsent`), both isolation/pool contradictions, and a
/// `renamed = { from }` naming a declared-and-not-itself-renamed construct (task 6.3).
/// The three unresolved shared-uplink references join them (bead dpaa2-controlplane-dla.4).
const REQUIRED_KINDS: &[Kind] = &[
    Kind::ReservedKernel,
    Kind::DuplicateName,
    Kind::RawLinkSelfLoop,
    Kind::RawMemberUnresolved,
    Kind::UnknownExtraFamily,
    Kind::TenantAbsent,
    Kind::PoolWithoutRestricted,
    Kind::RestrictedWithoutPool,
    Kind::RenamedFromDeclared,
    Kind::SteeringTenantUnresolved,
    Kind::UplinkUnresolved,
    Kind::ConsumerUnresolved,
];

fn load(file: &str) -> String {
    let path = format!(
        "{}/../../models/traces/intent/{file}.itf.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// The refused-arm check: parse.rs short-circuits with ONE refusal while the model carries
/// the whole set (the `intent_raw.qnt` DEVIATION), so the Rust refusal must be one of the set.
fn conforms(set: &[RawRefusal], rust: &ParseRefusal) -> bool {
    set.iter().any(|r| matches(r, rust))
}

/// Whether the parser's typed refusal is this model refusal: each model refusal maps to
/// exactly one [`ParseRefusal`] variant and every payload field the model carries must be equal.
#[allow(clippy::too_many_lines)] // one arm per model refusal
fn matches(model: &RawRefusal, rust: &ParseRefusal) -> bool {
    match (model, rust) {
        (
            RawRefusal::TenantAbsent { referrer, tenant },
            ParseRefusal::TenantAbsent {
                referrer: site,
                tenant: t,
            },
        ) => {
            // Crypto and extra carry no name; the model names them by their tenant.
            tenant == t
                && match (referrer, site) {
                    (Referrer::Port(n), TenantReferrer::Port(m))
                    | (Referrer::LinkEnd(n), TenantReferrer::Link(m))
                    | (Referrer::Fabric(n), TenantReferrer::Fabric(m)) => n == m,
                    (Referrer::Crypto(n), TenantReferrer::Crypto(_))
                    | (Referrer::Extra(n), TenantReferrer::Extra) => n == t,
                    _ => false,
                }
        }
        (
            RawRefusal::PoolWithoutRestricted { tenant, pool },
            ParseRefusal::PoolWithoutRestricted { tenant: t, pool: p },
        ) => tenant == t && pool == p,
        (
            RawRefusal::RestrictedWithoutPool { tenant },
            ParseRefusal::RestrictedWithoutPool { tenant: t },
        ) => tenant == t,
        (RawRefusal::ReservedKernel { name }, ParseRefusal::ReservedKernel { name: n }) => {
            name == n
        }
        (
            RawRefusal::SteeringTenantUnresolved {
                shared_uplink,
                tenant,
            },
            ParseRefusal::SteeringTenantUnresolved {
                shared_uplink: u,
                tenant: t,
                ..
            },
        )
        | (
            RawRefusal::ConsumerUnresolved {
                shared_uplink,
                tenant,
            },
            ParseRefusal::ConsumerUnresolved {
                shared_uplink: u,
                tenant: t,
                ..
            },
        ) => shared_uplink == u && tenant == t,
        (RawRefusal::DuplicateName { name }, ParseRefusal::DuplicateName { name: n }) => name == n,
        (
            RawRefusal::RawLinkSelfLoop { link, tenant },
            ParseRefusal::LinkSelfLoop { link: l, tenant: t },
        ) => link == l && tenant == t,
        (
            RawRefusal::RawMemberUnresolved { fabric, member },
            ParseRefusal::MemberUnresolved {
                fabric: f,
                member: m,
            },
        ) => fabric == f && member == m,
        (
            RawRefusal::UnknownExtraFamily { tenant, family },
            ParseRefusal::UnknownExtraFamily {
                tenant: t,
                family: f,
            },
        ) => tenant == t && family == f,
        (
            RawRefusal::RenamedFromDeclared { construct, from },
            ParseRefusal::RenamedFromDeclared {
                construct: c,
                from: f,
                ..
            },
        ) => construct == c && from == f,
        (
            RawRefusal::UplinkUnresolved {
                shared_uplink,
                port,
            },
            ParseRefusal::UplinkUnresolved {
                shared_uplink: u,
                port: p,
                ..
            },
        ) => shared_uplink == u && port == p,
        _ => false,
    }
}

/// Model refusal name to its one [`ParseRefusal`] twin. The model names come from the
/// `RawRefusal` sum, with `FromCompile` replaced by [`FROM_COMPILE_TWINS`].
const TWINS: &[(&str, &str)] = &[
    ("TenantAbsent", "TenantAbsent"),
    ("SteeringTenantUnresolved", "SteeringTenantUnresolved"),
    ("UplinkUnresolved", "UplinkUnresolved"),
    ("ConsumerUnresolved", "ConsumerUnresolved"),
    ("PoolWithoutRestricted", "PoolWithoutRestricted"),
    ("RestrictedWithoutPool", "RestrictedWithoutPool"),
    ("ReservedKernel", "ReservedKernel"),
    ("DuplicateName", "DuplicateName"),
    ("RawLinkSelfLoop", "LinkSelfLoop"),
    ("RawMemberUnresolved", "MemberUnresolved"),
    ("UnknownExtraFamily", "UnknownExtraFamily"),
    ("RenamedFromDeclared", "RenamedFromDeclared"),
];

/// The compile refusals the parser reuses through `FromCompile`: the ones the raw mirror decodes.
const FROM_COMPILE_TWINS: &[&str] = &[
    "TenantAbsent",
    "SteeringTenantUnresolved",
    "UplinkUnresolved",
    "ConsumerUnresolved",
];

/// Parser refusals with no model twin, each with why the model does not carry it.
const WAIVERS: &[(&str, &str)] = &[
    ("Malformed", "not a judgment; carries the upstream text"),
    (
        "MissingIntentTable",
        "the model does not carry the `[intent]` header",
    ),
    (
        "MissingSchemaKey",
        "the model does not carry the `[intent]` header",
    ),
    (
        "UnknownSchemaVersion",
        "the model does not carry the `[intent]` header",
    ),
    (
        "InvalidName",
        "the model has no interface-name validity check",
    ),
    (
        "InvalidRenameSource",
        "the model has no interface-name validity check",
    ),
    (
        "DpconPriorityOutOfRange",
        "the parse-side range bounds are not modelled",
    ),
    (
        "MacTableSizeOutOfRange",
        "the parse-side range bounds are not modelled",
    ),
    ("CountDeclared", "count and derived keys are not modelled"),
    (
        "DerivedFabricKey",
        "count and derived keys are not modelled",
    ),
    (
        "DpniPinned",
        "the dpni/mac slots are on the model's deliberately-not-modelled list",
    ),
    (
        "MalformedMac",
        "the dpni/mac slots are on the model's deliberately-not-modelled list",
    ),
    (
        "UplinkPortDeclaresMac",
        "the dpni/mac slots are on the model's deliberately-not-modelled list",
    ),
    ("MalformedDpmac", "the model carries dpmac as an int"),
    ("LinkWithRate", "link rate is not modelled"),
];

fn model_text(file: &str) -> String {
    let path = format!("{}/../../models/{file}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// Every model refusal has one parser twin, and every parser refusal is a twin or a
/// waiver, so neither side gains a refusal the other lacks (bead dpaa2-controlplane-t799.10).
#[test]
fn model_and_parser_refusals_are_total_both_ways() {
    let raw = sum_type_variants(&model_text("intent/intent_raw.qnt"), "RawRefusal");
    assert!(raw.iter().any(|n| n == "FromCompile"), "{raw:?}");
    let model: Vec<&str> = raw
        .iter()
        .map(String::as_str)
        .filter(|n| *n != "FromCompile")
        .chain(FROM_COMPILE_TWINS.iter().copied())
        .collect();
    let rust_twin = |m: &str| TWINS.iter().find(|(n, _)| *n == m).map(|(_, r)| *r);
    for m in &model {
        let rust = rust_twin(m).unwrap_or_else(|| panic!("model refusal {m} has no parser twin"));
        assert!(
            ParseRefusal::VARIANTS.contains(&rust),
            "twin {rust} of {m} is no ParseRefusal variant"
        );
    }
    for (m, _) in TWINS {
        assert!(model.contains(m), "twin row {m} is no model refusal");
    }
    for name in ParseRefusal::VARIANTS {
        let twin = TWINS.iter().any(|(_, r)| *r == name);
        let waived = WAIVERS.iter().any(|(w, _)| *w == name);
        assert!(
            twin != waived,
            "{name}: twin={twin} waived={waived}; want exactly one"
        );
    }
    for (w, _) in WAIVERS {
        assert!(
            ParseRefusal::VARIANTS.contains(w),
            "waiver {w} is no ParseRefusal variant"
        );
    }
}

/// The raw mirror decodes out of `FromCompile` exactly the compile refusals in
/// [`FROM_COMPILE_TWINS`]: any other compile refusal is an unknown raw refusal.
#[test]
fn the_mirror_decodes_only_the_from_compile_twins() {
    let compile = sum_type_variants(&model_text("intent/refuse.qnt"), "Refusal");
    for twin in FROM_COMPILE_TWINS {
        assert!(
            compile.iter().any(|c| c == twin),
            "{twin} is no compile refusal"
        );
    }
    let trace: serde_json::Value =
        serde_json::from_str(&load("rawDanglingTenantTrace")).expect("json");
    for name in &compile {
        let mut injected = trace.clone();
        injected["states"][0]["verdict"]["value"]["#set"]
            .as_array_mut()
            .expect("refusal set")
            .push(serde_json::json!({
                "tag": "FromCompile",
                "value": { "tag": name, "value": {} }
            }));
        let error = parse_raw_case(&injected.to_string())
            .err()
            .expect("an empty payload never decodes");
        let unknown = error.contains(&format!("unknown raw refusal `{name}`"));
        assert_eq!(
            unknown,
            !FROM_COMPILE_TWINS.contains(&name.as_str()),
            "FromCompile({name}): {error}"
        );
    }
}

#[test]
fn raw_traces_conform_to_the_config_parser() {
    let mut seen_accepted = false;
    let mut seen_kinds: BTreeSet<Kind> = BTreeSet::new();

    for file in TRACES {
        let case = parse_raw_case(&load(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let toml = to_toml(&case.raw);
        let rust = parse_str_typed(&toml);

        match &case.verdict {
            ModelVerdict::Ok(model_intent) => {
                seen_accepted = true;
                let mut rust_intent = rust.unwrap_or_else(|e| {
                    panic!("{file}: model accepts but parse.rs refuses: {e}\n--- TOML ---\n{toml}")
                });
                let mut model_intent = (**model_intent).clone();
                normalize(&mut rust_intent);
                normalize(&mut model_intent);
                assert_eq!(
                    rust_intent, model_intent,
                    "{file}: the parsed Intent diverges from the model's\n--- TOML ---\n{toml}"
                );
            }
            ModelVerdict::Refused(set) => {
                seen_kinds.extend(kinds(&case.verdict));
                let err = rust.err().unwrap_or_else(|| {
                    panic!("{file}: model refuses but parse.rs accepts\n--- TOML ---\n{toml}")
                });
                assert!(
                    conforms(set, &err),
                    "{file}: parse.rs refusal {err:?} matches no model refusal in {set:?}\n\
                     --- TOML ---\n{toml}"
                );
            }
        }
    }

    assert!(seen_accepted, "the corpus visited no accepted state");
    for kind in REQUIRED_KINDS {
        assert!(
            seen_kinds.contains(kind),
            "near-miss kind {kind:?} is absent from the trace corpus — an unpaired \
             near-miss is the gqf.39 hole shape; add a trace that reaches it"
        );
    }
}

#[test]
fn conformance_detects_a_diverging_intent() {
    // Mutating the raw under a frozen ParseOk must break the diff: bumping the
    // accepted crypto's flows (a leaf with no cross-references, so it still parses)
    // yields an Intent the model's frozen one no longer equals — the comparator must
    // catch it, so the accepted arm is not vacuous.
    let mut case = parse_raw_case(&load("rawAcceptedTrace")).expect("parse");
    let ModelVerdict::Ok(model_intent) = &case.verdict else {
        panic!("rawAcceptedTrace is not accepted");
    };
    case.raw.crypto[0].flows += 1;
    let mut rust_intent = parse_str(&to_toml(&case.raw)).expect("still parses");
    let mut model_intent = (**model_intent).clone();
    normalize(&mut rust_intent);
    normalize(&mut model_intent);
    assert_ne!(
        rust_intent, model_intent,
        "a bumped crypto flows must diverge from the frozen accepted Intent"
    );
}

#[test]
fn conformance_detects_a_diverging_shared_uplink() {
    // Dropping a consumer still parses, but the Intent no longer equals the frozen one.
    let mut case = parse_raw_case(&load("rawSharedUplinkAcceptedTrace")).expect("parse");
    let ModelVerdict::Ok(model_intent) = &case.verdict else {
        panic!("rawSharedUplinkAcceptedTrace is not accepted");
    };
    for u in case.raw.shared_uplinks.values_mut() {
        u.consumers.pop();
    }
    let mut rust_intent = parse_str(&to_toml(&case.raw)).expect("still parses");
    let mut model_intent = (**model_intent).clone();
    normalize(&mut rust_intent);
    normalize(&mut model_intent);
    assert_ne!(
        rust_intent, model_intent,
        "rawSharedUplinkAcceptedTrace: a dropped consumer must diverge from the frozen Intent"
    );
}

/// Changing one payload field of a frozen refusal breaks the refused-arm check, so the matcher
/// reads the payload and not only the variant (bead dpaa2-controlplane-t799.10).
#[test]
fn conformance_detects_a_changed_refusal_payload() {
    type Edit = fn(&mut RawRefusal);
    let cases: [(&str, Option<&str>, Edit); 5] = [
        ("rawReservedKernelTrace", None, |r| {
            if let RawRefusal::ReservedKernel { name } = r {
                *name = "root".into();
            }
        }),
        ("rawSelfLoopTrace", None, |r| {
            if let RawRefusal::RawLinkSelfLoop { tenant, .. } = r {
                *tenant = "c2".into();
            }
        }),
        ("rawPoolContradictionTrace", None, |r| {
            if let RawRefusal::RestrictedWithoutPool { tenant } = r {
                *tenant = "stray".into();
            }
        }),
        // parse.rs refuses `restr` first, so dropping it lets the pool refusal surface.
        ("rawPoolContradictionTrace", Some("restr"), |r| {
            if let RawRefusal::PoolWithoutRestricted { pool, .. } = r {
                *pool = "other".into();
            }
        }),
        ("rawUnknownFamilyTrace", None, |r| {
            if let RawRefusal::UnknownExtraFamily { tenant, .. } = r {
                *tenant = "c2".into();
            }
        }),
    ];
    for (file, dropped_tenant, edit) in cases {
        let mut case = parse_raw_case(&load(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        if let Some(tenant) = dropped_tenant {
            case.raw.tenants.remove(&tenant.into());
        }
        let rust = parse_str_typed(&to_toml(&case.raw)).expect_err("the raw still refuses");
        let ModelVerdict::Refused(mut set) = case.verdict else {
            panic!("{file} is not refused");
        };
        assert!(conforms(&set, &rust), "{file}: {rust:?} vs {set:?}");
        set.iter_mut().for_each(edit);
        assert!(
            !conforms(&set, &rust),
            "{file}: a changed payload still matches {rust:?}: {set:?}"
        );
    }
}

#[test]
fn conformance_refuses_a_raw_missing_shared_uplinks_or_a_malformed_one() {
    // A stale trace that lacks a model field must fail to decode, and so must a shared
    // uplink entry missing one of its fields.
    let trace: serde_json::Value = serde_json::from_str(&load("rawAcceptedTrace")).expect("json");
    let mut missing = trace.clone();
    missing["states"][0]["raw"]
        .as_object_mut()
        .expect("raw record")
        .remove("sharedUplinks");
    let error = parse_raw_case(&missing.to_string())
        .err()
        .expect("a missing key must not decode");
    assert!(error.contains("sharedUplinks"), "{error}");
    let mut malformed = trace;
    malformed["states"][0]["raw"]["sharedUplinks"] = serde_json::json!({ "#map": [["up0", {}]] });
    let error = parse_raw_case(&malformed.to_string())
        .err()
        .expect("a malformed shared uplink must not decode");
    assert!(error.contains("steeredBy"), "{error}");
}

#[test]
fn a_trace_with_two_states_fails_decode() {
    // Only one state is replayed, so a second one must not pass unread (bead dpaa2-controlplane-dla.3).
    let mut trace: serde_json::Value =
        serde_json::from_str(&load("rawAcceptedTrace")).expect("json");
    let states = trace["states"].as_array_mut().expect("states");
    states.push(states[0].clone());
    let error = parse_raw_case(&trace.to_string())
        .err()
        .expect("two states must not decode");
    assert!(error.contains("2 states"), "{error}");
}

/// Every trace under `models/traces/intent/` that starts with `raw` is listed, so a newly frozen
/// trace cannot go unreplayed (bead dpaa2-controlplane-dla.3).
#[test]
fn every_committed_trace_is_listed() {
    let dir = format!("{}/../../models/traces/intent", env!("CARGO_MANIFEST_DIR"));
    let on_disk: BTreeSet<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read {dir}: {e}"))
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".itf.json").map(str::to_owned))
        .filter(|n| n.starts_with("raw"))
        .collect();
    for file in TRACES {
        assert!(
            on_disk.contains(*file),
            "listed trace {file} is missing on disk"
        );
    }
    assert_eq!(
        on_disk.len(),
        TRACES.len(),
        "an unlisted trace file is present"
    );
}

#[test]
#[allow(clippy::too_many_lines)] // one case per refusal variant
fn matcher_maps_each_variant_to_its_typed_refusal() {
    let cases: Vec<(RawRefusal, ParseRefusal, bool)> = vec![
        (
            RawRefusal::ReservedKernel {
                name: "kernel".into(),
            },
            ParseRefusal::ReservedKernel {
                name: "kernel".into(),
            },
            true,
        ),
        (
            RawRefusal::DuplicateName { name: "p1".into() },
            ParseRefusal::DuplicateName { name: "p1".into() },
            true,
        ),
        (
            RawRefusal::RawLinkSelfLoop {
                link: "l1".into(),
                tenant: "c1".into(),
            },
            ParseRefusal::LinkSelfLoop {
                link: "l1".into(),
                tenant: "c1".into(),
            },
            true,
        ),
        (
            RawRefusal::RawMemberUnresolved {
                fabric: "f1".into(),
                member: "ghost".into(),
            },
            ParseRefusal::MemberUnresolved {
                fabric: "f1".into(),
                member: "ghost".into(),
            },
            true,
        ),
        (
            RawRefusal::UnknownExtraFamily {
                tenant: "c1".into(),
                family: "dpwidget".into(),
            },
            ParseRefusal::UnknownExtraFamily {
                tenant: "c1".into(),
                family: "dpwidget".into(),
            },
            true,
        ),
        (
            RawRefusal::TenantAbsent {
                referrer: Referrer::Port("p1".into()),
                tenant: "ghost".into(),
            },
            ParseRefusal::TenantAbsent {
                referrer: TenantReferrer::Port("p1".into()),
                tenant: "ghost".into(),
            },
            true,
        ),
        (
            RawRefusal::TenantAbsent {
                referrer: Referrer::Crypto("ghost".into()),
                tenant: "ghost".into(),
            },
            ParseRefusal::TenantAbsent {
                referrer: TenantReferrer::Crypto(1),
                tenant: "ghost".into(),
            },
            true,
        ),
        (
            RawRefusal::PoolWithoutRestricted {
                tenant: "stray".into(),
                pool: "restr".into(),
            },
            ParseRefusal::PoolWithoutRestricted {
                tenant: "stray".into(),
                pool: "restr".into(),
            },
            true,
        ),
        (
            RawRefusal::RestrictedWithoutPool {
                tenant: "restr".into(),
            },
            ParseRefusal::RestrictedWithoutPool {
                tenant: "restr".into(),
            },
            true,
        ),
        (
            RawRefusal::RenamedFromDeclared {
                construct: "e0".into(),
                from: "wan0".into(),
            },
            ParseRefusal::RenamedFromDeclared {
                kind: "port",
                construct: "e0".into(),
                from: "wan0".into(),
            },
            true,
        ),
        (
            RawRefusal::SteeringTenantUnresolved {
                shared_uplink: "up0".into(),
                tenant: "ghost".into(),
            },
            ParseRefusal::SteeringTenantUnresolved {
                shared_uplink: "up0".into(),
                tenant: "ghost".into(),
                accepted: vec!["kernel".into()],
            },
            true,
        ),
        (
            RawRefusal::UplinkUnresolved {
                shared_uplink: "up0".into(),
                port: "ghost".into(),
            },
            ParseRefusal::UplinkUnresolved {
                shared_uplink: "up0".into(),
                port: "ghost".into(),
                accepted: vec!["p1".into()],
            },
            true,
        ),
        (
            RawRefusal::ConsumerUnresolved {
                shared_uplink: "up0".into(),
                tenant: "ghost".into(),
            },
            ParseRefusal::ConsumerUnresolved {
                shared_uplink: "up0".into(),
                tenant: "ghost".into(),
                accepted: vec!["kernel".into()],
            },
            true,
        ),
        // A member refusal never reads as a TenantAbsent of the same names.
        (
            RawRefusal::TenantAbsent {
                referrer: Referrer::Fabric("f1".into()),
                tenant: "ghost".into(),
            },
            ParseRefusal::MemberUnresolved {
                fabric: "f1".into(),
                member: "ghost".into(),
            },
            false,
        ),
        // The same tenant at another site is another refusal.
        (
            RawRefusal::TenantAbsent {
                referrer: Referrer::LinkEnd("p1".into()),
                tenant: "ghost".into(),
            },
            ParseRefusal::TenantAbsent {
                referrer: TenantReferrer::Port("p1".into()),
                tenant: "ghost".into(),
            },
            false,
        ),
        // A name refusal that says "reserved" is not the reserved kernel.
        (
            RawRefusal::ReservedKernel {
                name: "kernel".into(),
            },
            ParseRefusal::InvalidName {
                kind: "port",
                name: ".".into(),
                reason: NameError::DotComponent,
            },
            false,
        ),
    ];
    for (model, rust, want) in &cases {
        assert_eq!(matches(model, rust), *want, "{model:?} vs {rust:?}");
        let pair = (format!("{:?}", model.kind()), rust.name());
        let paired = TWINS.iter().any(|(m, r)| *m == pair.0 && *r == pair.1);
        assert!(!want || paired, "{pair:?} is not a TWINS row");
    }
}
