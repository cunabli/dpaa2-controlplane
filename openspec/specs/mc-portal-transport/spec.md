# mc-portal-transport Specification

## Purpose
Carries MC commands natively over the fsl-mc-uapi ioctl — the control
plane's own MC driver: a pure MC v10 frame codec over the whitelisted
control-plane verb set, typestate handle lifecycle, one confined unsafe
call site, and a single-version firmware pin (ADR-0004 §2/§4/§5).
## Requirements
### Requirement: Frame encode and decode are pure functions
Encoding a control-plane command into its 64-byte MC v10 frame and decoding a response frame into its typed result SHALL be pure functions
with no I/O, so byte-level gates and property tests run offline
(ADR-0004 §5 — safe, explicit little-endian serialization).

#### Scenario: Encode matches the banked restool capture
- **WHEN** a verb from a frozen suite is encoded and compared, matched by
  command mnemonic, against the banked `.mc` capture corpus payload for
  the same verb and operands
- **THEN** the rendered frame bytes equal the captured restool payload,
  with no board attached

#### Scenario: Round-trip property holds
- **WHEN** any representable command is encoded and its frame decoded back
- **THEN** the decoded view agrees with the original operands for every
  generated case in the property suite

### Requirement: The command vocabulary is closed to the whitelist
The transport's command vocabulary SHALL be a closed set covering exactly
the control-plane verbs accepted by the kernel whitelist
(`docs/baseline/mc-ioctl-policy.md`); a command id outside that set SHALL
be unrepresentable by construction, not rejected at runtime (ADR-0004 §8:
no kernel change).

#### Scenario: Every encodable verb resolves against the policy table
- **WHEN** the test suite sweeps every constructible command variant
- **THEN** each one's mnemonic resolves to an accepted row of the
  generated ioctl-policy table, and the sweep fails if a variant has no row

#### Scenario: A write outside the whitelist cannot be built
- **WHEN** a developer attempts to construct a command for a
  non-whitelisted id (e.g. a runtime consumer verb)
- **THEN** no constructor exists for it — the attempt is a compile error,
  witnessed by a compile-fail test

### Requirement: Handle lifecycle is a family-marked typestate
A portal handle SHALL witness a successful MC open, be parameterized by
the object family it was opened for, accept commands only while open, and
be consumed by an explicit close that reports the MC's close status.
Use-after-close, double-close, and using a token with another family's
command SHALL be unrepresentable.

#### Scenario: Commands require the matching open handle
- **WHEN** a family's command is issued with a handle opened for a
  different family, or with a handle already consumed by close
- **THEN** the program does not compile, witnessed by compile-fail tests

#### Scenario: Close reports the firmware's verdict
- **WHEN** close is called on an open handle
- **THEN** the handle is consumed and the MC's close status is returned to
  the caller rather than swallowed

#### Scenario: A leaked handle is audited, not silently closed
- **WHEN** an open handle is dropped without an explicit close
- **THEN** a leak audit record is emitted and no close command is sent
  implicitly from the destructor

### Requirement: One in-flight command per portal by construction
The transport SHALL make two concurrent commands on one portal file
descriptor unrepresentable: issuing a command requires exclusive access to
the handle, and handles are not cloneable.

#### Scenario: Concurrent issue does not compile
- **WHEN** a test attempts to issue two commands through one handle
  concurrently or to clone the handle
- **THEN** the program does not compile, witnessed by a compile-fail test

### Requirement: Single-version firmware assertion at startup
The transport SHALL implement the MC v10 format exclusively, read the
firmware version before carrying any other command, and refuse with a
typed error to operate against a firmware it was not built for
(ADR-0004 §4).

#### Scenario: Version mismatch refuses before any command
- **WHEN** the reported firmware version differs from the built-for pin
- **THEN** the transport returns a typed version-mismatch refusal and no
  subsequent command is sent through it

### Requirement: Transport and firmware refusals are distinct typed surfaces
The transport SHALL distinguish, as separate typed outcomes: a completed
response, a firmware refusal, and a transport refusal (device-node
errors, busy and timeout) — so policy above can tell the kernel fence
from the firmware (ADR-0004 §6). On the fsl-mc-uapi path the kernel
returns an MC refusal as a bare errno with no response frame, and errno
values collide across the kernel fence and the firmware, so refusals
SHALL be typed by static disambiguation: a constructible word is proven
to pass the kernel allowlist, so its `-EACCES` SHALL be typed as the
firmware's authorization refusal; `-EPERM` SHALL be decided by the
row's `CAP_NET_ADMIN` fact and a startup capability self-read, with a
capability-lacking verb refused preflight before any ioctl; an errno no
static fact settles SHALL be a typed ambiguous outcome carrying both
candidates.

#### Scenario: Firmware authorization keeps its firmware identity
- **WHEN** a constructible command fails with `-EACCES`
- **THEN** the outcome is typed as the firmware's authorization refusal,
  never an allowlist refusal, because the vocabulary proof excludes the
  kernel fence

#### Scenario: Missing capability is refused before the ioctl
- **WHEN** a `CAP_NET_ADMIN`-requiring verb is invoked by a process
  without that capability
- **THEN** the backend refuses preflight with a typed capability error
  and no frame is sent

#### Scenario: Every MC status has a mapping row
- **WHEN** the status-mapping test sweeps the enumerated MC status table
- **THEN** every status decodes to exactly one typed outcome and an
  unknown status value is carried as a typed raw escape, never a panic

### Requirement: Unsafe stays confined to the one existing call site
All pointer-bearing code SHALL remain inside the single existing unsafe
module; everything crossing its boundary is a finished frame value. The
workspace-wide `unsafe_code = "forbid"` stands everywhere else
(ADR-0004 §5, ADR-0001 C4).

#### Scenario: The workspace lint witnesses the confinement
- **WHEN** the quality floor runs over the workspace
- **THEN** the forbid lint passes with the single module as the only
  opt-out, and the module contains the ioctl call site and nothing else

### Requirement: Each verb pins one command version
Every family×verb SHALL encode exactly one pinned MC command version
(restool selects versions at runtime; the portal pins them per the
single-firmware posture), and the pinned version SHALL be recorded in the
migration ledger row for that verb.

#### Scenario: The encoded id carries the pinned version
- **WHEN** a verb is encoded and its command id compared with the ledger's
  pinned-version column and the banked capture for the same verb
- **THEN** all three agree, and the test fails on any drift
