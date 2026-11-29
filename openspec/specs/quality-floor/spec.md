# quality-floor Specification

## Purpose
The repository's mechanized offline gate floor: which lanes a green floor
has run, what each lane refuses, and the standing claim that floor green
reproduces from a fresh clone with no machine-local state.
## Requirements

### Requirement: Embedded build inputs are git-tracked
Every file a crate embeds at compile time (an `include_str!` or
`include_bytes!` target) SHALL be tracked by git, and the floor SHALL
refuse a build whose embedded input is untracked, naming the file. A
fresh clone then compiles every test the sealed tree compiled
(mc-portal-backend review finding F-B: three regression pins compiled
only against machine-local capture files).

#### Scenario: An untracked embedded input fails the floor
- **WHEN** a test embeds a results capture that exists on the author's
  machine but is not tracked by git
- **THEN** the floor lane exits non-zero and names the untracked target,
  before any seal records a green floor

#### Scenario: A fresh clone reproduces floor green
- **WHEN** the floor is green at a commit and the commit is cloned onto a
  clean machine
- **THEN** every embedded input resolves and the same lanes pass

### Requirement: The floor executes the suite vacuity lint
The floor SHALL carry a lane that executes the board-suite vacuity lint
(mbt-harness requirement: every preflighted suite passes the vacuity
lint), so the lint's verdict gates every seal rather than running only
when a developer invokes the test by hand.

#### Scenario: A vacuous suite blocks the floor
- **WHEN** a rendered suite's preflight can no longer fail against its
  own expectations
- **THEN** the floor is red with the lint's refusal, and the seal that
  would have banked the vacuous suite does not happen
