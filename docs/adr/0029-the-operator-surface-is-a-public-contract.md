# ADR-0029: The operator surface is a public contract

- **Status:** Accepted — `nested-cli` grilling (ledger bead
  `dpaa2-controlplane-zkxr`)
- **Supersedes / relates to:** ADR-0001 (the control plane this surface
  fronts); ADR-0015 (the consent classes the porcelain defaults encode);
  ADR-0018 (the frontend crate apart from the imperative shell);
  ADR-0006 (the single writer a long-running frontend would have to
  share with)

## Context

The library converges a board to a declared intent and reaches every
object family through typed seams. The operator reaches the library
through `dpaa2ctl`. What `dpaa2ctl` accepts and emits is the only part of
the project a script, a unit file or a person outside the project binds
to: its command names, its option names, the shape of its results, the
way it reports failure.

Two audiences use it. One declares a topology and wants the board to
carry it safely. The other is an expert who needs one object inspected or
changed now, with nothing in the way. Their needs conflict on consent:
the first wants refusal by default, the second wants no questions.

The host is a third party to both. Interface names are declared in the
intent, written to the board as labels, and realized on the host through
systemd link files and udev. The board half is convergence; the host half
is not.

Text written for developers — decision records, design decisions, tracker
ids, board suite names — has no meaning to either audience, and an
identifier an operator can see becomes something they search for and
quote.

## Decision

1. **Four parents, nothing beside them.** Every command lives under
   `intent`, `object`, `mc` or `systemd`. The parent names the concern,
   so the path of a command states which machinery is involved.

2. **Porcelain and plumbing are separated by parent, and by consent.**
   `intent` (and `systemd`, which composes it) is porcelain: it acts
   through the declared intent, is safe by default, and expresses consent
   as options that override the default. `object` is plumbing: it acts on
   one object directly, assumes a privileged expert, and never asks. The
   plumbing may create state the reconciler cannot converge from; that is
   the expert's stated choice, not a defect of either layer.

3. **The tool is never interactive.** Where a question would go to a
   user, a command fails, or takes an option that states the answer in
   advance.

4. **`systemd` composes over `intent`; never the reverse.** `intent`
   commands change the board only and know nothing of the host.
   `systemd service` runs the same convergence and then the host step.
   `intent` reports a port's kernel interface name as an observation and
   neither acts on it nor judges by it.

5. **One vocabulary and one grammar.** Object verbs come from a closed
   set in which a word names one act for every family, using the
   firmware's own words where it has them. Families appear under their
   firmware names. A positional argument is an object identity
   (`family.N`, or `family.N.I` for an interface); everything else is a
   named option. An attribute carries the same words as an option, a JSON
   key and a table label. A default is the library's or does not exist.

6. **A result is typed first and rendered second.** The table is for
   people and may change. The JSON document is the contract: one document
   per invocation, raw values, defined by a schema that is checked
   against the tool's real output. A reading the board cannot give is
   stated as unknown, never as zero.

7. **A failure has a public code.** Each failure carries a number that is
   never reused and a plain name, defined in a published catalogue that
   the tool can explain offline. The exit code tells a negative answer, a
   usage error, a refusal before acting and a failure while acting apart.

8. **Nothing emitted refers to the development process.** Help, results,
   errors and diagnostics carry no decision record, design decision,
   task, tracker id, change name, board suite or register row. A reason
   such a reference used to carry is stated in plain words. Source
   comments keep their anchored references; they are not operator text.
   The rule is held by checks, not by review.

9. **The frontend adds no judgment.** A command is a projection of what
   the library observed or decided. A value shown by a read gates
   nothing. The domain, the order of acts and every judgment live in the
   library; the frontend parses, words and renders. An object verb is a
   mutation of the library: it reads the object, issues the verb's acts in
   order, checks each accepted act against the board, reads again and
   judges the two reads. The frontend maps that verdict to an exit code.

## Rejected alternatives

- **Families at the first level beside the intent commands.** One word
  shorter per plumbing call, but nothing in the path then separates the
  expert hatch from the safe commands, and the first level grows with
  every family.
- **A consent option on plumbing verbs.** The disruption class is a
  judgment the library makes for a plan step in context; a fixed class
  per verb in the frontend would be a new policy living in the wrong
  layer, and a flag every expert always types protects nothing.
- **`intent apply` performing the host step, with an opt-out.** It makes
  `intent` depend on the host integration and gives two commands the
  same effect. Composition from the `systemd` side keeps one direction.
- **Deriving the JSON from the domain types.** The contract would then
  move with every internal refactor.
- **Keeping evidence anchors in the plan.** They trace a refusal to its
  evidence for a developer, who has the source comment for that; to an
  operator they are noise that reads as an instruction to go and look
  something up.

## Revisit triggers

- A long-running consumer (a metrics exporter, a TUI) needs the board
  while commands write to it: the single-writer rule of ADR-0006 needs a
  sharing design before the consumer is built, and decision 3 needs a
  stated exception or a separate binary.
- Plumbing commands are asked to take their arguments as a document: the
  flat object document then needs a settable/observed split it does not
  have.
- A second schema version of any document kind is needed: the versioning
  and deprecation policy must be written before the first one ships.

## Consequences

- Command names, option names, JSON keys, error codes and exit codes are
  breaking-change surface. Renaming one is a decision, not a cleanup.
- Operator-visible strings in every crate are bound by decision 8, so the
  library's error and reason text is written for operators.
- Help text is authored as operator text in a catalogue beside the error
  codes, apart from the developer comment on the same item, and follows
  the same voice as every error sentence.
- An operator who uses `intent apply` alone gets a converged board whose
  interfaces keep the kernel's names until `systemd service apply` runs.
- An expert using `object` verbs can leave the board in a state only a
  reboot clears. The surface does not prevent it.
- The catalogue of error codes is permanent writing: each refusal needs a
  true and useful explanation, and a shipped code is never withdrawn.
