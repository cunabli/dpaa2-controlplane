# V-CONTENTION-1 — sustained root-portal contention (named unknown)

This row stays an honest unknown until a sitting witnesses it. Everything
below is an assumption pinned offline for that sitting, not a recorded
fact (mc-portal-backend task 8.1, bead dpaa2-controlplane-lah.29).

## The question

Does a long `dpaa2ctl ensure` converge degrade, stall, or misreport while
sustained kernel-side portal traffic contends for the same root portal
`/dev/dprc.1`?

## Why it is open

V-CONC-1 settled the single-opener law: `/dev/dprc.1` admits one opener at
a time, and a second opener fails `EINVAL` before any command reaches the
MC (ADR-0006). The portal transport reopens the device per command
(`ReopeningPortal`, `crates/dpaa2-mc/src/portal_backend.rs`) and retries a
collision a bounded number of times (`open_retrying`: `EINVAL`/`EBUSY`,
exhaustion reads Busy). Sustained contention therefore means repeated
benign collisions. No sitting has measured their aggregate effect on a
long converge.

## Candidate outcomes (assumed, to be tested)

- **Degrade**: the converge completes but takes longer, paying the retry
  backoff on each collision.
- **Stall**: one command exhausts `PORTAL_OPEN_ATTEMPTS` and the converge
  stops on `TransportRefusal::Busy`.
- **No MC-state divergence**: a collision fails before the MC sees a
  command, so the converged state is expected to match an uncontended
  run. This is the assumption most worth testing, not a fact.

A misreport (the converge claims success while the board disagrees) is
the outcome the sitting must rule out.

## Sitting shape (assumed)

- A scratch-scoped converge inside the ADR-0003 safety envelope; no
  resident object is mutated.
- A concurrent kernel-side portal traffic source runs for the whole
  converge.
- The measurement is the attempt journal of mc-portal-backend design D18:
  each refusal journals as an attempt, so a busy window of N refusals and
  one answer reads as N+1 attempts beside one capture.
- The verdict records findings on the contention profile (attempts per
  capture, converge time, final state). PASS/FAIL semantics are decided
  when the suite is authored.

## Trigger

The first sitting that drives a long converge while a concurrent
kernel-side portal writer runs inside the ADR-0003 envelope. Authoring the
runnable suite and scheduling that sitting are future work, started by
this trigger.
