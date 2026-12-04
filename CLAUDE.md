# dpaa2 controlplane

This repo builds a declarative, intent-based control plane for NXP LX2160's DPAA2 Management Complex (MC), written in Rust. It reifies a topology, performance, and usage intent into the MC objects that carry it; every object or resource the MC creates, controls, configures, or observes (DPNI, DPMAC, DPBP, DPIO, DPCON, DPMCP, DPRC, …), so those objects are used correctly and efficiently and their lifecycle is fully managed, from creation to teardown.

The goal is to replace the restool CLI interface (all scripts and entry points shipped via ls-main, such as ls-addni, ls-listmac, ls-delete), and eventually restool itself, with typestate-correct Rust that makes an invalid hardware topology unrepresentable and converges the board to the stated intent idempotently, level-triggered, with no persisted state.

## What we build

### Tenets

1. Open specifications design the tool. Each specification works backwards from a business outcome stated as direct benefits and gaps. ADRs record the fundamental definitions and agreements.
2. The repository is self-contained in information. It expects these tools on the system: pnpm, uv, git, openspec, cue.
3. The crates manage hardware resources through the fslmc kernel module, so performance and correctness are by construction. The code is Rust and follows 2026 best common practices.
4. The architecture is sans-io and hexagonal. Core crates carry few dependencies and are opinionated about the business problem of managing the DPAA2 Management Complex; adapters fan out to the best library or wire the tool into a concrete ecosystem.
5. The tool serves developer experience. Each spec and its implementation define and attain backtesting through TDD and named invariants.
6. Code favors clarity and long-term thinking: interfaces are modular and abstract; traits, generics and macros keep business structure apart from details.

### Structure

This rust monorepo stores the following crates/:

- dpaa2-api: the domain model of network objects, the trait seams, and the pure reconcile functions to solve and dispatch on using a sans-io and hexagonal architecture approach
- dpaa2-mc: southbound adapter that drives the MC objects over the restool shim and dpaa2-hal's kernel primitives, owning all policy (retry, tolerance, error mapping); a future ioctl portal drops in behind the same traits
- dpaa2-hal: typed, policy-free primitives for the kernel interfaces DPAA2 hardware is reached through (fsl-mc sysfs today; VFIO, netlink, and the MC-portal ioctl transport join with the change that consumes them)
- dpaa2-trace: zero-dependency leaf below dpaa2-api holding the wire-witness vocabulary — ordered captures (raw frame pair, family/verb names, run-scoped seq) that journal entries embed and emitters (quint lift, corpus decode, otel) consume under the ADR-0027 residence rule
- dpaa2-config: northbound adapter that parses the declarative topology intent into the backend-neutral model
- dpaa2-tools: the engine library; the imperative shell that drives convergence and the stable-naming stage, with no argument parsing
- dpaa2-cli: customer frontend that owns the dpaa2ctl binary: the command tree, the table and JSON views, the mapping onto the public error catalogue, and color
- dpaa2-verify: model-based-test harness — board/ renders operator batch suites and online drivers inside the safety envelope, intent/ holds the pure offline trace oracles

The repository also contains:
- docs/adr/: numbered decision records that track the current agreement as to what the library and crates target, what do not target, and its parts to do so
- docs/ROADMAP.md: contains the current design and execution roadmap for all the features planned and their state is tracked in openspecs
- README.md: succinct and clear presentation of the problem, the solution and an example of use
- CHANGELOG.md: semver-style description of the sequence of changes and entirely managed with cliff automatically

## How work is done

Rules keep their number wherever they sit; ADRs, specs and code cite them by it.

### Before starting

- **Rule 1.** Follow the directions in the prompt. Stop and ask when the how is not prescribed.
- Work is organized by outcome: a result someone benefits from, stated with how it is known to be done. Each outcome in flight has one record: what done means, the steps in order and the current one, what each step needs from the user, the decisions taken, and what landed with its evidence. The tracker is only the vehicle; in beads the record is an epic labelled `campaign` with the steps as child beads.
- **Rule 7.** Resume from the outcome's record, not from the prompt. Before stating what is next: read the record and the current step in full (a truncated preview is not a read), compare its order with what can start and what waits, check the step's premises against the repository, and say what was not read or verified.

### While working

- **Rule 2.** Architecture comes first: the code MUST be structured at all times so that encapsulation never requires a heavy rewrite.
- **Rule 3.** With openspec, follow the tasks' dependency structure and never run all tasks in parallel, so learnings from one task reapply to the next.
- **Rule 4.** With openspec and beads, do ONE TASK AT A TIME, through its acceptance criteria, before any dependent task.
- **Rule 5.** TDD drives spec tasks. Tests written for an openspec implementation MUST match the spec; read the spec as a Gherkin behavioral test.
- **Rule 6.** Every judgment the engine renders ships with its self-application checks: a fixpoint test (the judgment applied to its own converged output yields the identity verdict) and a twin-side verdict re-derivation in replay (the harness re-derives the verdict it replays, never trusts structure alone). Instances: the converged-intent re-admits fixpoint tests (`crates/dpaa2-verify/tests/admission_oracle.rs`) and the `check_pair` verdict re-derivation (`crates/dpaa2-verify/tests/orchestration_replay.rs`).
- **Rule 8.** A sentence tracks nothing. Record a decision on the outcome in the turn it is made; make an order that matters a dependency with its reason; turn work found on the way into a tracked step or a recorded drop before the current step closes.
- Keep unit and integration tests separate, following Rust idioms.
- Anchor annotations in specs and code to ADRs.
- Write explanations in active voice, third person, succinctly.

### Done means

- A step is done when its acceptance is met with evidence, not when its code is written.
- `scripts/checks/quality-floor.sh` passes: cargo build, fmt, clippy, clippy --tests, test --workspace, doc.
- docs/adr and docs/ROADMAP.md are up to date with the change.

### Commits

- Commit messages are conventional, carry assistance authorship and a reference to the spec phase, and say why the change takes place in few, simple words. The `.githooks` commit-msg hook enforces the mechanics (title and body bounds, `Change:` and `BeadId:` trailers).
- Each commit stands alone and is amendable until sealed; branches may be forked to reorder commits for independent review.

<!-- BEGIN BEADS INTEGRATION v:1 profile:minimal hash:6cd5cc61 -->
## Beads Issue Tracker

This project uses **bd (beads)** for issue tracking. Run `bd prime` to see full workflow context and commands.

### Quick Reference

```bash
bd ready              # Find available work
bd show <id>          # View issue details
bd update <id> --claim  # Claim work
bd close <id>         # Complete work
```

### Rules

- Use `bd` for ALL task tracking — do NOT use TodoWrite, TaskCreate, or markdown TODO lists
- Run `bd prime` for detailed command reference and session close protocol
- Use `bd remember` for persistent knowledge — do NOT use MEMORY.md files

**Architecture in one line:** issues live in a local Dolt DB; sync uses `refs/dolt/data` on your git remote; `.beads/issues.jsonl` is a passive export. See https://github.com/gastownhall/beads/blob/main/docs/SYNC_CONCEPTS.md for details and anti-patterns.

## Agent Context Profiles

The managed Beads block is task-tracking guidance, not permission to override repository, user, or orchestrator instructions.

- **Conservative (default)**: Use `bd` for task tracking. Do not run git commits, git pushes, or Dolt remote sync unless explicitly asked. At handoff, report changed files, validation, and suggested next commands.
- **Minimal**: Keep tool instruction files as pointers to `bd prime`; use the same conservative git policy unless active instructions say otherwise.
- **Team-maintainer**: Only when the repository explicitly opts in, agents may close beads, run quality gates, commit, and push as part of session close. A current "do not commit" or "do not push" instruction still wins.

## Session Completion

This protocol applies when ending a Beads implementation workflow. It is subordinate to explicit user, repository, and orchestrator instructions.

1. **File issues for remaining work** - Create beads for anything that needs follow-up
2. **Run quality gates** (if code changed) - Tests, linters, builds
3. **Update issue status** - Close finished work, update in-progress items
4. **Handle git/sync by active profile**:
   ```bash
   # Conservative/minimal/default: report status and proposed commands; wait for approval.
   git status

   # Team-maintainer opt-in only, unless current instructions forbid it:
   git pull --rebase
   git push
   git status
   ```
5. **Hand off** - Summarize changes, validation, issue status, and any blocked sync/commit/push step

**Critical rules:**
- Explicit user or orchestrator instructions override this Beads block.
- Do not commit or push without clear authority from the active profile or the current user request.
- If a required sync or push is blocked, stop and report the exact command and error.
<!-- END BEADS INTEGRATION -->
