# Spec Delta

## ADDED Requirements

### Requirement: The tier-C board program is two sittings split by verdict class
The tier-C unknowns SHALL run as two sittings split by class, not size:
S1 carries the lifecycle faces (low novelty, no reboot, census-clean
close), S2 carries the refusal and destructive faces. S2 SHALL run only
after S1's captures are banked and the refusal-verdict logic is
re-proven offline against them — the unwitnessed status-mapping class
is isolated in one sitting with its calibration already in hand, so a
kill in S1 never costs the destructive dprtc act.

#### Scenario: S1 carries the lifecycle faces
- **WHEN** the S1 suite is rendered
- **THEN** it holds the dpci pair create with the root-ancestor connect
  and link/peer reads, the dpdcei create/read/destroy with the
  V-DPDCEI-1 probes riding, the dpdmai explicit-shape lifecycle, and
  the dpdbg create, second-create refusal, and destroy — and no reboot

#### Scenario: S2 is gated on banked S1 evidence
- **WHEN** S2 is scheduled before S1's captures are banked and the
  verdict logic is re-proven offline against them
- **THEN** the gate refuses the sitting

#### Scenario: S2 carries the refusal and destructive faces
- **WHEN** the S2 suite is rendered
- **THEN** it holds the dpaiop refusal set (create, open and
  destroy-of-nonexistent, and the token-0 get_api_version probe —
  module-linked unknown, observable either way) and the dprtc reads,
  create-refusal, and destroy

#### Scenario: The dprtc destroy is the final act before the closing reboot
- **WHEN** the S2 schedule is rendered
- **THEN** the dprtc destroy (kernel PTP unbound first) is the last
  scheduled act, the read-back confirms absence, and the closing reboot
  restores the DPL-born dprtc.0 by the verified recovery direction

#### Scenario: The dpdbg refusal face needs a clean census
- **WHEN** the S1 preflight finds a pre-existing dpdbg object in the
  census
- **THEN** the sitting refuses to run the dpdbg face — a stray object
  would alias the second-create refusal

### Requirement: Refusal-differential verdicts are refereed at the tap
A tier-C refusal-differential verdict SHALL compare at the capture-tap
level, where the raw response frame carries the true MC status below
the errno-flattening ioctl surface; the engine's inferred status is
checked against the tap, never trusted. The dpdbg second-create
refusal in S1 SHALL calibrate the inferred-status verdict logic before
S2 consumes it.

#### Scenario: The tap contradicts the inferred status
- **WHEN** a refusal's tap-witnessed MC status disagrees with the
  status the engine inferred from the errno
- **THEN** the verdict reports the mismatch as a failure of the
  inference, not a pass on the errno alone

#### Scenario: The unwitnessed status mapping banks as a finding
- **WHEN** the dpaiop create refusal is tapped
- **THEN** the observed status-to-errno mapping for MC status 0x6 is
  banked as a finding with its raw frames — the 0x8-to-ENAVAIL mapping
  is already precedented by the dead-open probe

### Requirement: Tier-C vacuity rulings precede the sittings
Each tier-C family SHALL carry a one-sentence vacuity ruling, recorded
before any sitting, naming its non-vacuous observable — so the vacuity
lint judges the suite against the ruled observable instead of killing a
correct sitting. The rulings: for dpaiop the tap-witnessed refusal IS
the family's non-vacuous observable; for dprtc and dpdbg the degenerate
singleton attribute or census read-back counts; for dpci, dpdcei, and
dpdmai the lifecycle read-backs are ordinary observables.

#### Scenario: A refusal-only family passes the lint
- **WHEN** the vacuity lint reads the S2 dpaiop suite whose only
  observables are tap-witnessed refusals
- **THEN** the lint accepts the suite under the recorded ruling instead
  of refusing it as vacuous

#### Scenario: A ruling missing before the sitting is a refusal
- **WHEN** a tier-C suite reaches preflight and its family has no
  recorded vacuity ruling
- **THEN** the sitting does not run

### Requirement: The tier-C register sweep disposes every baseline unknown
At acceptance, every tier-C baseline unknown SHALL land in exactly one
disposition: answered-by-sitting, moot-by-construction (the typed shape
makes the probe unnecessary), or trigger-anchored by a stated condition
— never by a roadmap number, since conditions outlive numbers.

#### Scenario: A shape-mooted unknown needs no probe
- **WHEN** the sweep reaches the dpci options face
- **THEN** it is disposed moot-by-construction — the options word is
  unrepresentable in the typed shape, so no sitting probes it

#### Scenario: A deferred unknown is anchored to a condition
- **WHEN** the sweep reaches an unknown no sitting in this change can
  answer, such as the dpdmai consumer-side half
- **THEN** its row states the enabling condition ("a qdma-capable
  kernel joins the reference pair", "a dpci consumer exists", "the
  debug facility is born") and cites no roadmap number
