//! The sitting-vacuity lint's shared core (models/board/README.md "Sitting vacuity"): the
//! step-grep extraction over a suite script and the two-direction check of a suite's greps
//! against a preflight's named greps. The per-suite test and the convention-discovering lint
//! (portal-evidence-hardening, bead dpaa2-controlplane-ova.3) both judge through it.

#![allow(dead_code)] // each test binary uses its own slice of the module

/// Every `grep -q…` the suite runs against a step's output, as `(step, pattern)`: the quoted
/// arguments between `grep` and the `"$RESULTS/step-N-out.txt"` target (single or double
/// quotes, one or several `-e`). The writer's own error greps target `$WERR`, not a step.
pub fn suite_step_greps(suite: &str) -> Vec<(u32, String)> {
    let mut greps = Vec::new();
    for line in suite.lines() {
        let mut rest = line;
        while let Some(at) = rest.find("grep -q") {
            let tail = &rest[at..];
            let Some(target) = tail.find("\"$RESULTS/step-") else {
                break;
            };
            let step: u32 = tail[target + "\"$RESULTS/step-".len()..]
                .split('-')
                .next()
                .and_then(|n| n.parse().ok())
                .unwrap_or_else(|| panic!("a step number in {line:?}"));
            let mut args = &tail[..target];
            while let Some(open) = args.find(['\'', '"']) {
                let quote = &args[open..=open];
                let close = args[open + 1..]
                    .find(quote)
                    .unwrap_or_else(|| panic!("an unclosed quote in {line:?}"));
                greps.push((step, args[open + 1..open + 1 + close].to_owned()));
                args = &args[open + close + 2..];
            }
            rest = &tail[target..];
        }
    }
    greps
}

/// The suite's greps and a preflight's named greps close the loop, one refusal per gap: a
/// suite grep with neither a preflight nor a live-only reason is unwitnessed, and a named grep
/// the suite no longer runs is vacuous (it can no longer fail against the suite).
pub fn refusals(suite: &str, preflight: &[(u32, &str)], live_only: &[(u32, &str)]) -> Vec<String> {
    let greps = suite_step_greps(suite);
    if greps.is_empty() {
        return vec!["the extraction found no step greps in the suite".to_owned()];
    }
    let named: Vec<(u32, &str)> = preflight.iter().chain(live_only).copied().collect();
    let mut out = Vec::new();
    for (step, pattern) in &greps {
        if !named.contains(&(*step, pattern.as_str())) {
            out.push(format!(
                "step {step} grep {pattern:?} has neither a preflight nor a live-only reason"
            ));
        }
    }
    for (step, pattern) in &named {
        if !greps.iter().any(|(s, p)| s == step && p == pattern) {
            out.push(format!(
                "step {step} entry {pattern:?} names a grep the suite no longer runs"
            ));
        }
    }
    out
}
