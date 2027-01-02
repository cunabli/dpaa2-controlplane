# Architecture: the layers between an operator and the Management Complex

This document states what the library offers, layer by layer, how the
layers compose, and how a CLI user and a library user are meant to use
them. It states the model. `CONTEXT.md` holds the vocabulary,
`docs/adr/` holds the decisions, `models/README.md` explains the Quint
side.

## The one rule

Every change to the board is an **act**: one Management Complex command
or one kernel write. Every layer above the act only chooses which acts
to issue, in which order, and what to read around them. No layer has a
second way to change the board.

The library core never talks to the board itself. It states, as a small
set of Rust traits, the acts and the reads it needs: this document calls
that set the **contract**. A **backend** is anything that implements the
contract: the restool program, the MC portal, the kernel's sysfs files,
or the fake board the tests use. The core is written against the
contract only, so it runs unchanged on any backend, and a backend holds
no logic of its own beyond carrying one act or one read.

## The layers

```mermaid
flowchart TD
    subgraph cli["dpaa2-cli: the frontend"]
        PORC["Porcelain<br/>intent plan, apply, status"]
        PLUMB["Plumbing<br/>object family verb"]
        SEAT["Assembly<br/>builds the backends, opens the run"]
    end
    subgraph config["dpaa2-config"]
        FILE["Intent file reader"]
    end
    subgraph tools["dpaa2-tools: the flows"]
        RUN["Run<br/>the root and the backends, fixed;<br/>the only issuer of a verb"]
        PIPE["Pipeline<br/>ordered passes: observe, plan, issue, observe"]
        MUT["Mutation<br/>read, verb, check, read, judge"]
    end
    subgraph api["dpaa2-api: the core, no IO"]
        COMPILE["Intent compile<br/>intent and inventory to a plan or a refusal"]
        PLAN["Pure planning<br/>census to the verbs a pass needs"]
        VERB["Verb<br/>one family, one action,<br/>a typed order of acts"]
        ACT["Contract<br/>the acts and the reads"]
        JOURNAL["Journal<br/>every act issued, in order"]
        FAKE["Fake board"]
    end
    subgraph trace["dpaa2-trace"]
        CAPTURE["Capture<br/>a command frame and its outcome"]
    end
    subgraph mc["dpaa2-mc: the backends"]
        BACK["restool, MC portal, sysfs,<br/>and the per-family routing"]
    end
    subgraph hal["dpaa2-hal"]
        PRIM["Kernel primitives<br/>sysfs files, portal transport"]
    end
    subgraph verify["dpaa2-verify: the harness"]
        HARNESS["Replay oracles, board suites"]
    end
    BOARD["Management Complex and kernel"]

    PORC --> FILE
    FILE --> COMPILE
    PORC --> PIPE
    PLUMB --> MUT
    SEAT --> RUN
    SEAT --> BACK
    PIPE --> COMPILE
    PIPE --> PLAN
    PIPE --> RUN
    MUT --> RUN
    RUN --> VERB
    VERB --> ACT
    RUN --> JOURNAL
    JOURNAL --> CAPTURE
    BACK -. implements .-> ACT
    FAKE -. implements .-> ACT
    BACK --> PRIM
    PRIM --> BOARD
    HARNESS -. "drives acts, replays journals" .-> ACT
```

| Layer | What it is | What it guarantees | Who reaches it | Rust home | Quint twin | How the twin is held |
|---|---|---|---|---|---|---|
| **Act** | One MC command or one kernel write, and the reads. The contract: the only thing a backend implements. | The wire form of each command is the firmware's. A backend holds no order and no policy on what follows what. | Backends, the fake board, the board harness | stated in `dpaa2-api` `contract/`; implemented by `dpaa2-mc` over `dpaa2-hal`; the fake in `dpaa2-api`; wire witnesses in `dpaa2-trace` | `models/core/machine.qnt` (the object machine and its action guards), `models/core/ioctl_policy.qnt`, the family records of `models/families/` | ITF replay and the conformance corpus in `dpaa2-verify`, board suites |
| **Verb** | For one family and one action (create, destroy, connect, disconnect, assign, unassign, config, bind, unbind): the typed order of its acts, stated once in the verb table. It reads nothing and judges nothing; a conditional act is chosen from facts the caller passes in. | An order the firmware or the kernel refuses does not compile. Every issuer runs the same order. | Library users, through a run | `dpaa2-api` `families/` | the verb's act list in `models/orchestration/mutation.qnt` (`actsInRequiredOrder`); the lifecycle twins of `models/families/` | a test holds the model's verb list and the Rust table equal; `compile_fail` witnesses |
| **Mutation** | The plumbing flow around one verb: read the object, issue the verb, check each accepted act against the board, read again, judge the two reads. | A verdict that says what changed, re-derived from the reads and never from the acts' answers. Nothing is undone. | `object` commands; library users | `dpaa2-tools` `orchestration/mutation` | `models/orchestration/mutation.qnt` (`judge` and its invariants) | frozen verdicts re-derived by `dpaa2-verify` in replay; the self-application check |
| **Pass and pipeline** | The reconciler. A pass observes one concern, plans the difference to the intent, and issues verbs; the pipeline runs the passes in a fixed order and observes again. | Convergence that is level-triggered and idempotent, with no persisted state: every state a stopped run leaves is one the board shows and the next pass resumes. | `intent` commands; library users | `dpaa2-tools` `orchestration/`; the pure planning in `dpaa2-api` `plan/` | `models/orchestration/pipeline.qnt` (ORCH invariants), `models/families/pool_lifecycle.qnt`, `models/retro/reconciler.qnt` | ITF replay of the planner by `dpaa2-verify`, the converged-intent fixpoint tests, board suites |
| **Intent** | The declared topology, compiled against the board's inventory into a plan or a typed refusal. | An intent the hardware cannot carry is refused before any act. | `intent` commands; library users | `dpaa2-config` (parse), `dpaa2-api` `intent/` | `models/intent/` | simulated invariants, scenario pairing, directed runs |
| **Frontend** | The command tree, the views, the error catalogue. | A stable operator contract (ADR-0029). It holds no board logic. | Operators | `dpaa2-cli` | none | binary-level snapshot tests |

## Which crate does what

Each crate depends only on the crates above it in this table, except
where its row says otherwise.

| Crate | Role | Holds | Depends on |
|---|---|---|---|
| `dpaa2-trace` | The vocabulary of what was witnessed on the wire. | Captures (a command frame and its outcome), their order within a run, and the exporters. No board logic. | nothing |
| `dpaa2-hal` | Typed access to the kernel interfaces. | The fsl-mc sysfs files and the MC portal transport, as primitives with no policy. | nothing |
| `dpaa2-api` | The core: the domain and the contract. | The object families, their laws and their verbs (`families/`), the contract and the fake board (`contract/`), the pure planning (`plan/`), the intent compile (`intent/`), the journal. It performs no IO. | `dpaa2-trace` |
| `dpaa2-config` | The intent file reader. | Parsing the declarative topology file into the intent of `dpaa2-api`. | `dpaa2-api` |
| `dpaa2-mc` | The backends. | The contract implemented over restool, over the MC portal and over sysfs; the per-family routing between them; retry, tolerance and error mapping. | `dpaa2-api`, `dpaa2-hal`, `dpaa2-trace` |
| `dpaa2-tools` | The flows. | The run, the mutation, the passes and the pipeline. No argument parsing. | `dpaa2-api`, `dpaa2-trace` |
| `dpaa2-cli` | The frontend and the place a run is assembled. | The `dpaa2ctl` binary: the command tree, the views, the error catalogue. It builds the backends and opens the run. | all of the above |
| `dpaa2-verify` | The test harness against the models and the board. | The trace replayers and their oracles, the board suite generator and its drivers. It drives acts directly to qualify a backend. | `dpaa2-api`, `dpaa2-hal`, `dpaa2-mc`, `dpaa2-trace` |

## One request, traced

```
intent apply
  pass "pool grow" decides: one more dpbp is needed
    verb "dpbp create"        one unit, a typed order, stated once
      act: create dpbp        one MC command
      act: set-label          one MC command
      act: plug               one MC command

object dpbp create
  mutation: read, the same verb "dpbp create", check, read, judge
```

## How the layers compose

- **Downwards only.** A layer calls the layer below it and never skips
  one: a pass and a mutation issue verbs, a verb issues acts. Nothing
  above the verb names an MC command.
- **The two flows are siblings.** The pipeline and the mutation differ
  only in who decides: the reconciler decides for the pipeline, the
  operator for the mutation. Both issue the same verbs, so a create by
  `intent apply` and a create by `object <family> create` are the same
  acts in the same order and leave the same object.
- **A verb forbids little.** Its type refuses only an order the MC or
  the kernel refuses, and an order that would leave a state the next
  read could not recognise. Every other restriction is policy and lives
  in the flow that wants it: what the reconciler chooses is in the pass,
  what the plumbing refuses is in the mutation. The plumbing stays an
  escape hatch because verbs are small and compose freely.
- **An act changes the board at most once.** A backend may read as much
  as it needs to carry that one change: to find where to send it and to
  confirm it landed. It never sends a second change. The bus rescan the
  restool backend runs after a change is the one named exception.
- **A verb performs no IO.** It is a value that yields its acts in the
  only order its type allows; the run sends each act to a backend.
- **Reads belong to the flows.** A verb does not read. The mutation
  reads one object before and after; a pass reads its census. What a
  stopped verb leaves is found by the next read, from what the MC and
  the kernel hold (label, plugged, bound, drawn).
- **The run carries the facts of a run.** The root container and the
  backends are taken in once, where the frontend assembles them, and
  are fixed for the run. No layer asks a backend for them and no
  function takes them as a loose argument.
- **One journal.** The run records each act as it is issued, in one
  vocabulary, for the product and the harness alike. The journal is
  also the undo ledger of a failed apply.

```mermaid
erDiagram
    RUN ||--|| ROOT : "is opened on"
    RUN ||--|{ BACKEND : "holds"
    RUN ||--|| JOURNAL : "writes"
    RUN ||--o{ VERB : "issues"
    PIPELINE ||--|{ PASS : "orders"
    PASS }o--|| PLAN : "derives from a census"
    PASS ||--o{ VERB : "asks the run for"
    MUTATION ||--|| VERB : "wraps one"
    MUTATION ||--|| VERDICT : "judges"
    FAMILY ||--o{ VERB : "has one row per action"
    VERB ||--|{ ACT : "orders"
    ACT }o--|| CONTRACT : "is stated by"
    BACKEND }|--|| CONTRACT : "implements"
    JOURNAL ||--o{ ACT : "records"
    INTENT ||--|| PLAN : "compiles to"
```

## How it is meant to be used

Freedom grows downwards and the guardrail changes with it.

| The user wants | Uses | Guardrail |
|---|---|---|
| The board to carry a topology | **Intent**: `dpaa2ctl intent apply`, or the pipeline from the library | The reconciler decides every act; admission refuses what cannot fit. |
| To act on one object by hand | **Mutation**: `dpaa2ctl object <family> <verb>`, or the mutation from the library | The flow's reads, its refusals and its verdict. |
| To build another flow | **Verbs**, through a run, from the library | The typestate: a wrong order does not compile. |
| To add a backend, or qualify one | **Acts**: the contract | The firmware's own refusals, and the model's guards in replay. |

The CLI offers the first two. The library offers the first three. The
contract is for backends and for the harness.

## Where each guardrail lives

A bad situation is stopped at the lowest layer that can name it.

| Bad situation | Stopped by |
|---|---|
| An act in an order the firmware or the kernel refuses | the verb's typestate, at compile time |
| A family and action pair the hardware does not have | the verb table: the pair has no row |
| An act on an object the operator may not touch | the mutation's refusal, from its read |
| A topology the board cannot carry | the intent compile and admission, before any act |
| Two parts of a run disagreeing on the root | the run: the root has one owner |
| A board left inconsistent by a stop or by an outside actor | not prevented: detected by the next read, then repaired by a pass or reported by a verdict |

## Undecided

These boxes are drawn above and their details are not ruled yet.

- The names of the two lowest layers and of the plumbing flow. The model
  `mutation.qnt` says a *mutation* issues a verb's *acts*; this document
  follows it.
- The type and name of the run, and which crate holds it. The diagram
  draws it in `dpaa2-tools`.
- Whether `dpaa2-tools` names any backend crate. The table above says it
  does not: the flows are written against the contract, and only the
  frontend and the harness name `dpaa2-mc`.
- Which crate holds the verb table and its typestates, and whether the
  lifecycle typestates of `dpaa2-api` `families/` become them. The
  diagram draws them in `dpaa2-api`, where ADR-0018 places a family's
  verb surface.
- What a journal row of a verb is.
