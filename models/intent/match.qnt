// The identity ladder as a pure relation, and the four laws it owes (openspec
// change `intent-layer`, task 6.4, bead gqf.52; ADR-0015 decisions 9-12). This
// is the hole-poker ADR-0015's revisit trigger names: bounded matching over a
// small alphabet, because identity bugs live at sizes 2-3 and the rename-swap
// flaw (decision 10) was found by hand. `matchRelation` re-associates an edited
// intent's compiled objects to the board a prior converge left, anchor-first
// then label-second, two passes on the label rung; `converge` applies the plan
// (intent/observed.qnt); the four named laws below pin what the ladder promises.
//
// THE TWO-PASS ALGORITHM (ADR-0015 decisions 9-11), in order, each stage
// binding only objects the earlier stages left free:
//   0. Duplicate refusal (design D4; matcher-unification). A dprc, dpsw, or
//      dpdmux construct whose (family, container, label) labels two or more
//      board rows REFUSES Ambiguous before any rung binds, configs unread.
//   1. Anchor rung (decision 9, anchor-first). Every anchored compiled object
//      (anchor != empty) binds to the board object of the same family whose
//      anchor set is equal — hardware vouches for the identity, so no label and
//      no `from` is consulted. A rename of an anchored port is therefore free
//      (the anchor binds it whatever its name); moving a port to another dpmac
//      changes the anchor, so it binds NOTHING here and falls to create+remove —
//      a rewire, not a rename, and the anchor wins (decision 9, recorded so it
//      is not read later as a bug).
//   1b. Peer rung (design D1; matcher-unification — the wire as an anchor). Every
//      still-free unanchored compiled object with a wired end binds to the unused
//      unanchored board object of its (family, container) observed wired to that
//      same end.
//   2. Label rung pass 1 (decision 10 rule (ii), the swap fix). Every still-free
//      unanchored compiled object binds to the unused unanchored board object of
//      its (family, container) whose label equals its name; several candidates
//      bind by min id when their configs agree (design D2; matcher-unification)
//      and are deferred when they differ — EXCEPT a CONTESTED rename
//      source: a board object whose label is named by some `from` clause AND
//      whose config disagrees with the exact claimant. Deferring the contested
//      source to pass 2 is what stops the swap `wan0<->e0` from binding new-e0 to
//      old-e0's object and "repairing" its attributes; gating on config (not a
//      flat exclusion) is what lets the swap SELF-NEUTRALIZE — once the labels
//      are swapped the configs agree, so pass 1 binds them directly and the
//      `from` matches nothing (see labelPass1 for the full argument).
//   3. Label rung pass 2 (decision 10, the rename widening). Every still-free
//      unanchored compiled object carrying `from` binds to the unused unanchored
//      board object of its (family, container) whose label equals its `from`.
//      These bindings are the
//      `renamed` set — self-neutralization watches it go empty once the board
//      carries the new labels.
//   4. Leftover rung (decision 11, indiscernibility; design D5 (matcher-unification) collision
//      policies). First the label collisions: a still-free compiled object whose
//      name labels several unused rows of its (family, container) binds a row of
//      equal config; if the rows left still differ in config, REFUSE
//      Ambiguous(family, container, label), otherwise they are interchangeable
//      and bind by min id. Then the label-blind remainder per (family,
//      container): if two or more board objects remain with a compiled object
//      wanting one and their configs are not all interchangeable, REFUSE
//      Ambiguous(family, container, "") — a guess could rewire hardware.
//      Otherwise bind greedily (all-interchangeable -> any bijection is sound; a
//      lone candidate -> the single choice), leftover compiled create, leftover
//      board remove.
//
// Named invariants (the four families, each citing its decision, plus the
// injectivity law the extended relation owes):
//   frameLaw (decision 12) — an edit touching only construct c perturbs no
//     object outside c's cone above hitless; here, byte-identical outside the
//     cone, ordinal renumbering notwithstanding (decision 8).
//   renameSelfNeutralizes (decision 10) — after a converge under a rename, the
//     same intent re-matches with an identity binding and an empty `renamed` set:
//     the `from` clause is inert, a second converge is a no-op.
//   convergeIdempotent (decisions 9-11) — converge(intent, converge(intent, b))
//     == converge(intent, b): the board is a fixpoint.
//   swapCorrect (decision 10) — the wan0<->e0 swap over a board carrying both
//     labels yields exactly two hitless relabels, cross-bound, never a
//     create/destroy nor an attribute repair.
//   matchInjective (decision 15; design D3, matcher-unification) — a match
//     binds no board row to two compiled rows and no compiled row to two board
//     rows.
// Apalache-marked subset: none (simulator-only, corpus-wide seal — see
//   intent/alphabet.qnt compileLaws and intent/observed.qnt header).
//
// RUST TWINS OF THIS MODULE (shipped, tasks 6.5–6.7; ADR-0015 "the Rust
// pairing/property twin runs the same relation on real strings"):
//   - dpaa2-api: the reconciler's matcher (this two-pass relation on real
//     construct names and dpmac sets) and the disruption-classed `MatchPlan`
//     whose headline is `planClass` (`crates/dpaa2-api/src/matcher.rs`, task
//     6.5). Its cone is the derived-object closure, not this layer's
//     per-construct singleton (intent/observed.qnt outsideCone).
//   - dpaa2-verify: the pairing twin that runs `matchRelation` against the Rust
//     matcher the way NAME_RANK is linted against `str::cmp`
//     (`tests/intent_identity_props.rs`), plus the MBT edit replay that drives
//     the edit alphabet (intent/edits.qnt) through the Rust converge and diffs
//     the board (`tests/intent_edit_replay.rs`, task 6.7).
module intent_match {
  import types.* from "../core/types"            // Family (Dpni, Dpsw, ...)
  import intent_observed.* from "./observed"     // CompiledObject, Observed, ObservedBoard, MatchPlan, MatchVerdict, apply, planClass, outsideCone, ...

  // ---- stage helpers ----

  // The rename SOURCES: every non-empty `from` in the compiled set. Pass 1
  // excludes board objects labelled by one of these (decision 10 rule (ii)).
  pure def exclusionSet(compiled: Set[CompiledObject]): Set[str] =
    compiled.fold(Set(), (acc, c) => if (c.from != "") acc.union(Set(c.from)) else acc)

  pure def isPaired(pairs: Set[MatchPair], c: CompiledObject): bool =
    pairs.exists(p => p.compiled == c)

  pure def usedIds(pairs: Set[MatchPair]): Set[int] = pairs.map(p => p.id)

  // ---- the accumulator threaded through the stages ----
  // `pairs` every binding so far, `renamed` the pass-2 subset, `used` the bound
  // board ids (a board object binds at most once).

  type MatchAcc = { pairs: Set[MatchPair], renamed: Set[MatchPair], used: Set[int] }

  pure val EMPTY_ACC: MatchAcc = { pairs: Set(), renamed: Set(), used: Set() }

  // Stage 1 — anchor rung. Bind each anchored compiled object to the same-family
  // board object with an equal anchor set (anchors are unique, so the min-id
  // tie-break never actually chooses between two).
  pure def anchorRung(board: ObservedBoard, compiled: Set[CompiledObject], acc0: MatchAcc): MatchAcc =
    compiled.filter(c => c.anchor != Set()).fold(acc0, (acc, c) =>
      val cand = board.filter(o =>
        o.family == c.family and o.anchor == c.anchor and not(acc.used.contains(o.id)))
      val i = pickMinId(cand)
      if (i == -1) acc
      else { pairs: acc.pairs.union(Set({ compiled: c, id: i })),
             renamed: acc.renamed, used: acc.used.union(Set(i)) })

  // Stage 1b — peer rung (design D1; matcher-unification). Bind each still-free
  // unanchored compiled object with a wired end to the unused unanchored board
  // object of its (family, container) observed wired to that end; a wired end
  // holds one object, so the min-id tie-break never chooses between two.
  pure def peerRung(board: ObservedBoard, compiled: Set[CompiledObject], acc0: MatchAcc): MatchAcc =
    compiled.filter(c => c.anchor == Set() and c.peer != "" and not(isPaired(acc0.pairs, c))).fold(acc0, (acc, c) =>
      val cand = board.filter(o =>
        o.family == c.family and o.container == c.container and o.anchor == Set()
          and o.peer == c.peer and not(acc.used.contains(o.id)))
      val i = pickMinId(cand)
      if (i == -1) acc
      else { pairs: acc.pairs.union(Set({ compiled: c, id: i })),
             renamed: acc.renamed, used: acc.used.union(Set(i)) })

  // Stage 2 — label rung pass 1. Bind each still-free unanchored compiled object
  // to the unused unanchored board object of its (family, container) whose label
  // equals its name. Interchangeable candidates (one config) bind by min id,
  // claimed through acc.used (design D2; matcher-unification); candidates whose
  // configs differ are deferred to the leftover rung's label collisions —
  // EXCEPT a CONTESTED rename source: a board object whose label is named
  // by some `from` clause AND whose config disagrees with the exact claimant.
  //
  // The exclusion is conditional on config for a reason ADR-0015 decisions 10 and
  // 11 share. A flat exclusion of every rename source (the first reading of rule
  // (ii)) fixes the swap's FIRST converge but breaks self-neutralization: once the
  // board carries the swapped labels, the `from` clauses still name existing
  // objects, so a flat exclusion re-defers them to pass 2 and the swap oscillates
  // forever. Gating on config mismatch resolves both: on the first converge the
  // exact match is a config REPAIR (the object the operator moved a name away from
  // holds the wrong config), so it is deferred to the rename rung; on the second
  // converge the object already holds the right config, so the exact match is a
  // no-op and binds directly, the `from` matches nothing (self-neutralized). When
  // the two configs are EQUAL the objects are indiscernible at that position
  // (decision 11), so the exact bind is sound whether it is a "swap" or not.
  pure def labelPass1(board: ObservedBoard, compiled: Set[CompiledObject], exclusions: Set[str], acc0: MatchAcc): MatchAcc =
    compiled.filter(c => c.anchor == Set() and not(isPaired(acc0.pairs, c))).fold(acc0, (acc, c) =>
      val cand = board.filter(o =>
        o.family == c.family and o.container == c.container and o.anchor == Set()
          and o.label == c.name
          and not(exclusions.contains(o.label) and o.config != c.config)
          and not(acc.used.contains(o.id)))
      val i = pickMinId(cand)
      if (i == -1 or cand.map(o => o.config).size() > 1) acc
      else { pairs: acc.pairs.union(Set({ compiled: c, id: i })),
             renamed: acc.renamed, used: acc.used.union(Set(i)) })

  // Stage 3 — label rung pass 2, the rename widening. Bind each still-free
  // unanchored compiled object carrying `from` to the unused unanchored board
  // object of its (family, container) whose label equals its `from`; record the
  // binding in `renamed`.
  pure def labelPass2(board: ObservedBoard, compiled: Set[CompiledObject], acc0: MatchAcc): MatchAcc =
    compiled.filter(c => c.anchor == Set() and c.from != "" and not(isPaired(acc0.pairs, c))).fold(acc0, (acc, c) =>
      val cand = board.filter(o =>
        o.family == c.family and o.container == c.container and o.anchor == Set()
          and o.label == c.from and not(acc.used.contains(o.id)))
      val i = pickMinId(cand)
      if (i == -1) acc
      else val pr = { compiled: c, id: i }
        { pairs: acc.pairs.union(Set(pr)),
          renamed: acc.renamed.union(Set(pr)), used: acc.used.union(Set(i)) })

  // ---- stage 4: indiscernibility (ADR-0015 decision 11; design D5; matcher-unification) ----

  pure def leftoverAll(compiled: Set[CompiledObject], acc: MatchAcc): Set[CompiledObject] =
    compiled.filter(c => c.anchor == Set() and not(isPaired(acc.pairs, c)))

  pure def bindMin(acc: MatchAcc, c: CompiledObject, cand: ObservedBoard): MatchAcc =
    val i = pickMinId(cand)
    if (i == -1) acc
    else { pairs: acc.pairs.union(Set({ compiled: c, id: i })),
           renamed: acc.renamed, used: acc.used.union(Set(i)) }

  // -- label collisions: the unused rows of c's (family, container) labelled
  //    with its name, which pass 1 left because their configs differ.
  pure def labelRows(board: ObservedBoard, acc: MatchAcc, c: CompiledObject): ObservedBoard =
    board.filter(o =>
      o.family == c.family and o.container == c.container and o.anchor == Set()
        and o.label == c.name and not(acc.used.contains(o.id)))

  // Config read-back narrows the collision first: a row of equal config
  // collides on the full key, so any one of them is sound.
  pure def labelConfigRung(board: ObservedBoard, compiled: Set[CompiledObject], acc0: MatchAcc): MatchAcc =
    leftoverAll(compiled, acc0).fold(acc0, (acc, c) =>
      bindMin(acc, c, labelRows(board, acc, c).filter(o => o.config == c.config)))

  // The rows left differ in config: which one to repair is a guess.
  pure def labelRefusals(board: ObservedBoard, compiled: Set[CompiledObject], acc: MatchAcc): Set[MatchRefusal] =
    leftoverAll(compiled, acc)
      .filter(c => labelRows(board, acc, c).map(o => o.config).size() > 1)
      .map(c => Ambiguous({ family: c.family, container: c.container, label: c.name }))

  // The rows left share one config: interchangeable, bind by min id.
  pure def labelFungibleRung(board: ObservedBoard, compiled: Set[CompiledObject], acc0: MatchAcc): MatchAcc =
    leftoverAll(compiled, acc0).fold(acc0, (acc, c) => bindMin(acc, c, labelRows(board, acc, c)))

  // -- the label-blind remainder, per (family, container).

  // The unanchored compiled objects and unused unanchored board objects a
  // (family, container) still has after the label collisions.
  pure def leftoverCompiled(compiled: Set[CompiledObject], acc: MatchAcc, f: Family, k: str): Set[CompiledObject] =
    leftoverAll(compiled, acc).filter(c => c.family == f and c.container == k)
  pure def leftoverObserved(board: ObservedBoard, acc: MatchAcc, f: Family, k: str): ObservedBoard =
    board.filter(o => o.family == f and o.container == k and o.anchor == Set() and not(acc.used.contains(o.id)))

  // The (family, container) scopes with any unanchored compiled leftover — the
  // only ones a refusal or a leftover binding can concern.
  pure def leftoverScopes(compiled: Set[CompiledObject], acc: MatchAcc): Set[(Family, str)] =
    leftoverAll(compiled, acc).map(c => (c.family, c.container))

  // Ambiguous (decision 11): a scope whose leftover cannot be resolved without a
  // guess that could rewire hardware — two or more leftover board objects with a
  // compiled object wanting one, whose configs are not all interchangeable. When
  // every leftover config (board AND compiled) is equal, any bijection is
  // observably equivalent, so it is sound, not a guess; when at most one board
  // object and one compiled object remain, there is a single choice, no guess.
  pure def ambiguousScope(board: ObservedBoard, compiled: Set[CompiledObject], acc: MatchAcc, f: Family, k: str): bool =
    val lc = leftoverCompiled(compiled, acc, f, k)
    val lo = leftoverObserved(board, acc, f, k)
    val cfgs = lc.map(c => c.config).union(lo.map(o => o.config))
    and {
      lc != Set(),
      lo != Set(),
      not(lc.size() <= 1 and lo.size() <= 1),
      cfgs.size() > 1,
    }

  pure def ambiguityRefusals(board: ObservedBoard, compiled: Set[CompiledObject], acc: MatchAcc): Set[MatchRefusal] =
    leftoverScopes(compiled, acc)
      .filter(s => ambiguousScope(board, compiled, acc, s._1, s._2))
      .map(s => Ambiguous({ family: s._1, container: s._2, label: "" }))

  // Remainder binding (only when no scope is ambiguous): bind each leftover
  // compiled object greedily to the min-id unused unanchored board object of its
  // (family, container). Sound because the scope is not ambiguous
  // (all-interchangeable or a single candidate), so any surviving choice is
  // observably equivalent.
  pure def leftoverRung(board: ObservedBoard, compiled: Set[CompiledObject], acc0: MatchAcc): MatchAcc =
    leftoverAll(compiled, acc0).fold(acc0, (acc, c) =>
      bindMin(acc, c, leftoverObserved(board, acc, c.family, c.container)))

  // -- singleton-by-construction families (design D4; matcher-unification): a
  //    dprc, dpsw, or dpdmux construct holds one row, so two or more rows of
  //    its (family, container, label) are environment-made and refuse whatever
  //    their configs say; no fungible or min-id arm ever sees them.
  pure val SINGLETON_FAMILIES: Set[Family] = Set(Dprc, Dpsw, Dpdmux)

  pure def duplicateRefusals(board: ObservedBoard, compiled: Set[CompiledObject]): Set[MatchRefusal] =
    compiled
      .filter(c => SINGLETON_FAMILIES.contains(c.family) and board.filter(o =>
        o.family == c.family and o.container == c.container and o.label == c.name).size() > 1)
      .map(c => Ambiguous({ family: c.family, container: c.container, label: c.name }))

  // ---- the matching relation ----

  // Total: MatchOk(plan) or MatchRefused(non-empty set). Runs the stages; on an
  // ambiguous label collision or scope it refuses before binding the rest, so a
  // refusing converge computes no plan and (via converge) mutates nothing.
  pure def matchRelation(board: ObservedBoard, compiled: Set[CompiledObject]): MatchVerdict =
    val drefs = duplicateRefusals(board, compiled)
    if (drefs != Set()) MatchRefused(drefs) else
    val exclusions = exclusionSet(compiled)
    val a1 = anchorRung(board, compiled, EMPTY_ACC)
    val a1b = peerRung(board, compiled, a1)
    val a2 = labelPass1(board, compiled, exclusions, a1b)
    val a3 = labelPass2(board, compiled, a2)
    val a3k = labelConfigRung(board, compiled, a3)
    val lrefs = labelRefusals(board, compiled, a3k)
    if (lrefs != Set()) MatchRefused(lrefs)
    else
      val a3f = labelFungibleRung(board, compiled, a3k)
      val refs = ambiguityRefusals(board, compiled, a3f)
      if (refs != Set()) MatchRefused(refs)
      else
        val a4 = leftoverRung(board, compiled, a3f)
        val created = compiled.filter(c => not(isPaired(a4.pairs, c)))
        val removed = boardIds(board).exclude(a4.used)
        MatchOk({ pairs: a4.pairs, renamed: a4.renamed, created: created, removed: removed })

  // ---- converge: match then apply (a refused converge mutates nothing) ----

  pure def converge(compiled: Set[CompiledObject], board: ObservedBoard): ObservedBoard =
    match matchRelation(board, compiled) {
      | MatchOk(plan) => apply(board, plan)
      | MatchRefused(_) => board
    }

  // The headline disruption class of a converge (decision 12); a refused converge
  // is hitless (it changes nothing).
  pure def convergeClass(compiled: Set[CompiledObject], board: ObservedBoard): Class =
    match matchRelation(board, compiled) {
      | MatchOk(plan) => planClass(board, plan)
      | MatchRefused(_) => Hitless
    }

  // ---- the four laws (pure; the machine and the directed runs share them) ----

  // frameLaw (decision 12): the objects outside the touched cone are byte-identical
  // across a converge — no transition above hitless, ordinal renumbering
  // notwithstanding (decision 8). `pre` is the board before the perturbation,
  // `post` the board after the converge that followed it.
  pure def frameLaw(pre: ObservedBoard, post: ObservedBoard, touched: Set[str]): bool =
    outsideCone(pre, touched) == outsideCone(post, touched)

  // convergeIdempotent (decisions 9-11): the board is a fixpoint. Stated over
  // converge (re-deriving the plan) rather than over a fixed plan re-applied:
  // a fixed plan with a non-empty `created` re-applied would mint a SECOND fresh
  // object, so apply-of-apply is not the fixpoint — re-matching is (the created
  // object now matches by anchor/label). This is the law ADR-0015's decisions
  // 9-11 promise; the parcel's apply(plan, apply(plan, b)) form holds only for a
  // create-free plan, noted here.
  pure def convergeIdempotent(compiled: Set[CompiledObject], board: ObservedBoard): bool =
    converge(compiled, converge(compiled, board)) == converge(compiled, board)

  // renameSelfNeutralizes (decision 10): after one converge under a rename, the
  // SAME intent re-matches with no rename widening consumed — the `renamed` set is
  // empty because the board now carries the new labels, so pass 1 binds them
  // directly. A second converge is therefore a no-op (see convergeIdempotent).
  pure def renameSelfNeutralizes(compiled: Set[CompiledObject], board: ObservedBoard): bool =
    match matchRelation(converge(compiled, board), compiled) {
      | MatchOk(plan) => plan.renamed == Set()
      | MatchRefused(_) => false
    }

  // Injectivity (design D3; matcher-unification): a match binds no board row to
  // two compiled rows and no compiled row to two board rows. A refusal binds
  // nothing, so it holds vacuously.
  pure def matchInjective(compiled: Set[CompiledObject], board: ObservedBoard): bool =
    match matchRelation(board, compiled) {
      | MatchOk(plan) => and {
          plan.pairs.map(p => p.id).size() == plan.pairs.size(),
          plan.pairs.map(p => p.compiled).size() == plan.pairs.size(),
        }
      | MatchRefused(_) => true
    }

  // ---- directed runs (pnpm model:test; task 6.4 witnesses) ----

  // A board object and a compiled construct, at the grain the ladder matches.
  // Root-placed, unwired, single-row shapes.
  pure def observedObj(family: Family, id: int, label: str, anchor: Set[int], config: int): Observed =
    { family: family, id: id, label: label, container: "", anchor: anchor, peer: "", config: config }
  pure def compiledObj(family: Family, name: str, anchor: Set[int], config: int, fromName: str): CompiledObject =
    { family: family, name: name, row: 0, container: "", anchor: anchor, peer: "", config: config, from: fromName }

  // The plan of a successful match, or a sentinel empty plan on refusal (only the
  // ambiguity run reads the refused arm, through matchRelation directly).
  pure def planOf(board: ObservedBoard, compiled: Set[CompiledObject]): MatchPlan =
    match matchRelation(board, compiled) {
      | MatchOk(plan) => plan
      | MatchRefused(_) => { pairs: Set(), renamed: Set(), created: Set(), removed: Set() }
    }

  // -- swapCorrect (decision 10): the counterexample that motivated pass 1's
  //    exclusion. Board carries two unanchored dpnis labelled "wan0" (config 0)
  //    and "e0" (config 1); the intent swaps their names, each config travelling
  //    WITH its object. The naive one-pass matcher would bind new-"wan0"
  //    (wanting config 1) to old-"wan0" (config 0) and repair its config
  //    disruptively; the two-pass matcher cross-binds and emits two hitless
  //    relabels. Pins: exactly two pairs, both consumed a rename, cross-bound,
  //    nothing created or removed, no config change, headline hitless.
  run swapCorrectTest =
    val board = Set(
      observedObj(Dpni, 10, "wan0", Set(), 0),
      observedObj(Dpni, 20, "e0", Set(), 1))
    val compiled = Set(
      compiledObj(Dpni, "wan0", Set(), 1, "e0"),    // the port formerly called e0, now wan0
      compiledObj(Dpni, "e0", Set(), 0, "wan0"))    // the port formerly called wan0, now e0
    val plan = planOf(board, compiled)
    val wan0Pair = plan.pairs.filter(p => p.compiled.name == "wan0")
    val e0Pair = plan.pairs.filter(p => p.compiled.name == "e0")
    all {
      plan.pairs.size() == 2,
      plan.renamed == plan.pairs,               // both bound through the rename rung
      plan.created == Set(),
      plan.removed == Set(),
      wan0Pair.exists(p => p.id == 20),          // new wan0 <- old e0's object
      e0Pair.exists(p => p.id == 10),            // new e0   <- old wan0's object
      // each surviving object keeps its own config (no attribute repair)
      converge(compiled, board) == Set(
        observedObj(Dpni, 20, "wan0", Set(), 1),
        observedObj(Dpni, 10, "e0", Set(), 0)),
      convergeClass(compiled, board) == Hitless,
    }

  // -- a lone rename is boundary, not hitless: the old name leaves the
  //    externally-held set (decision 12). Board "wan0"; intent "e0" from "wan0".
  run plainRenameBoundaryTest =
    val board = Set(observedObj(Dpni, 10, "wan0", Set(), 0))
    val compiled = Set(compiledObj(Dpni, "e0", Set(), 0, "wan0"))
    val plan = planOf(board, compiled)
    all {
      plan.renamed.size() == 1,
      plan.created == Set(),
      plan.removed == Set(),
      convergeClass(compiled, board) == Boundary,
      converge(compiled, board) == Set(observedObj(Dpni, 10, "e0", Set(), 0)),
    }

  // -- anchor wins: renaming an anchored port binds by dpmac regardless of name,
  //    and consumes NO rename widening (decision 9). Board dpni on dpmac.7
  //    labelled "wan0"; intent "e0" on dpmac.7 (no `from` needed).
  run anchorRenameFreeTest =
    val board = Set(observedObj(Dpni, 10, "wan0", Set(7), 0))
    val compiled = Set(compiledObj(Dpni, "e0", Set(7), 0, ""))
    val plan = planOf(board, compiled)
    all {
      plan.pairs == Set({ compiled: compiledObj(Dpni, "e0", Set(7), 0, ""), id: 10 }),
      plan.renamed == Set(),
      converge(compiled, board) == Set(observedObj(Dpni, 10, "e0", Set(7), 0)),
    }

  // -- rewire, not rename (decision 9): moving the port to dpmac.8 changes the
  //    anchor, so the old dpni is removed and a fresh one created — disruptive.
  run rewireIsDisruptiveTest =
    val board = Set(observedObj(Dpni, 10, "wan0", Set(7), 0))
    val compiled = Set(compiledObj(Dpni, "wan0", Set(8), 0, ""))
    val plan = planOf(board, compiled)
    all {
      plan.pairs == Set(),
      plan.removed == Set(10),
      plan.created == compiled,
      convergeClass(compiled, board) == Disruptive,
    }

  // -- a single drifted unanchored label repairs hitlessly (decision 9): board
  //    object labelled "" (wiped), intent still names it — one candidate, no
  //    ambiguity, a set-label repair.
  run driftRepairTest =
    val board = Set(observedObj(Dpni, 10, "", Set(), 0))
    val compiled = Set(compiledObj(Dpni, "wan0", Set(), 0, ""))
    all {
      converge(compiled, board) == Set(observedObj(Dpni, 10, "wan0", Set(), 0)),
      convergeClass(compiled, board) == Hitless,
    }

  // -- ambiguity refuses by name (decision 11): two unanchored dpnis with drifted
  //    labels and DIFFERENT configs, the intent still names two — no label
  //    discriminator and configs not interchangeable, so a guess could rewire.
  //    The converge refuses and mutates nothing.
  run ambiguityRefusesTest =
    val board = Set(
      observedObj(Dpni, 10, "", Set(), 0),
      observedObj(Dpni, 20, "", Set(), 1))
    val compiled = Set(
      compiledObj(Dpni, "l1", Set(), 0, ""),
      compiledObj(Dpni, "l2", Set(), 1, ""))
    all {
      match matchRelation(board, compiled) {
        | MatchRefused(rs) => rs == Set(Ambiguous({ family: Dpni, container: "", label: "" }))
        | MatchOk(_) => false
      },
      converge(compiled, board) == board,       // refusal mutates nothing
    }

  // -- indiscernible-but-equal matches arbitrarily and soundly (decision 11):
  //    two unanchored dpnis, drifted labels, IDENTICAL config; the intent names
  //    two with that config -> a bijection, no refusal.
  run indiscernibleArbitraryTest =
    val board = Set(
      observedObj(Dpni, 10, "", Set(), 0),
      observedObj(Dpni, 20, "", Set(), 0))
    val compiled = Set(
      compiledObj(Dpni, "l1", Set(), 0, ""),
      compiledObj(Dpni, "l2", Set(), 0, ""))
    val plan = planOf(board, compiled)
    all {
      plan.pairs.size() == 2,
      plan.created == Set(),
      plan.removed == Set(),
    }

  // -- convergeIdempotent and renameSelfNeutralizes on the swap (decision 10):
  //    the board is a fixpoint after one converge, and the second match consumes
  //    no rename widening.
  run selfNeutralizesTest =
    val board = Set(
      observedObj(Dpni, 10, "wan0", Set(), 0),
      observedObj(Dpni, 20, "e0", Set(), 1))
    val compiled = Set(
      compiledObj(Dpni, "wan0", Set(), 1, "e0"),
      compiledObj(Dpni, "e0", Set(), 0, "wan0"))
    all {
      renameSelfNeutralizes(compiled, board),
      convergeIdempotent(compiled, board),
    }

  // -- the frame law directly (decision 12): a ConfigEdit to "e0" over a
  //    two-object board leaves "wan0" byte-identical. `pre` is the converged
  //    board, `post` the board after the edited converge.
  run frameLawTest =
    val base = Set(
      compiledObj(Dpni, "wan0", Set(7), 0, ""),
      compiledObj(Dpni, "e0", Set(8), 0, ""))
    val pre = converge(base, Set())
    val edited = Set(
      compiledObj(Dpni, "wan0", Set(7), 0, ""),
      compiledObj(Dpni, "e0", Set(8), 1, ""))              // config bumped on e0 only
    val post = converge(edited, pre)
    all {
      frameLaw(pre, post, Set("e0")),               // wan0 untouched
      not(frameLaw(pre, post, Set())),              // e0 genuinely changed (cone non-empty)
      convergeClass(edited, pre) == Hitless,        // an attribute assert
    }

  // -- an additive edit does not renumber siblings (decision 8, the payoff of an
  //    ordinal-free matcher): adding "lan0" leaves wan0 and e0 byte-identical.
  run addFrameTest =
    val base = Set(
      compiledObj(Dpni, "wan0", Set(7), 0, ""),
      compiledObj(Dpni, "e0", Set(8), 0, ""))
    val pre = converge(base, Set())
    val added = base.union(Set(compiledObj(Dpni, "lan0", Set(), 0, "")))
    val post = converge(added, pre)
    all {
      frameLaw(pre, post, Set("lan0")),
      convergeClass(added, pre) == Disruptive,      // the create itself is disruptive
    }

  // -- the collision arms (design D5; matcher-unification): rows of the
  //    construct "fab" in container "t", one per row of a software-fabric
  //    forwarder, all labelled with the construct name.
  pure def fabRow(id: int, peer: str, config: int): Observed =
    { family: Dpni, id: id, label: "fab", container: "t", anchor: Set(), peer: peer, config: config }
  pure def fabCompiled(row: int, peer: str, config: int): CompiledObject =
    { family: Dpni, name: "fab", row: row, container: "t", anchor: Set(), peer: peer, config: config, from: "" }

  // -- selection: the peer rung beats the min-id tie-break. Row 2 is wired to
  //    member m2, row 1 (the lesser handle) is unwired; the claimant wired to m2
  //    takes row 2 and row 1 stays free for the other claim.
  run peerSelectsTest =
    val board = Set(fabRow(1, "", 0), fabRow(2, "m2", 0))
    val compiled = Set(fabCompiled(0, "m1", 0), fabCompiled(1, "m2", 0))
    val plan = planOf(board, compiled)
    all {
      plan.pairs == Set(
        { compiled: fabCompiled(1, "m2", 0), id: 2 },
        { compiled: fabCompiled(0, "m1", 0), id: 1 }),
      convergeIdempotent(compiled, board),
      renameSelfNeutralizes(compiled, board),
    }

  // -- traversal: two edges, two rows, no shared claim. Each row is wired to
  //    one member, handles in the opposite order to the rows; each claimant
  //    takes its own wire and the binding stays injective across converges.
  run injectiveTraversalTest =
    val board = Set(fabRow(1, "m2", 0), fabRow(2, "m1", 0))
    val compiled = Set(fabCompiled(0, "m1", 0), fabCompiled(1, "m2", 0))
    val plan = planOf(board, compiled)
    all {
      plan.pairs == Set(
        { compiled: fabCompiled(0, "m1", 0), id: 2 },
        { compiled: fabCompiled(1, "m2", 0), id: 1 }),
      matchInjective(compiled, board),
      matchInjective(compiled, converge(compiled, board)),
      converge(compiled, board) == board,
    }

  // -- config read-back narrows a label collision: two unwired rows of differing
  //    config, two claimants of those configs; each takes the row of its config.
  run collisionConfigKeyTest =
    val board = Set(fabRow(1, "", 0), fabRow(2, "", 1))
    val compiled = Set(fabCompiled(0, "", 1), fabCompiled(1, "", 0))
    all {
      planOf(board, compiled).pairs == Set(
        { compiled: fabCompiled(0, "", 1), id: 2 },
        { compiled: fabCompiled(1, "", 0), id: 1 }),
      convergeIdempotent(compiled, board),
    }

  // -- fungible arm (design D2; matcher-unification): two unwired rows of one
  //    config collide on the full key, so any injective assignment is sound —
  //    a config edit on the construct binds both, asserting the new config.
  run collisionFungibleTest =
    val board = Set(fabRow(1, "", 0), fabRow(2, "", 0))
    val compiled = Set(fabCompiled(0, "", 1), fabCompiled(1, "", 1))
    val plan = planOf(board, compiled)
    all {
      plan.pairs.size() == 2,
      plan.created == Set(),
      plan.removed == Set(),
      convergeIdempotent(compiled, board),
      renameSelfNeutralizes(compiled, board),
    }

  // -- rejection: two rows of one (family, container, label) whose configs
  //    differ, one claimant matching neither; repairing either is a guess, so
  //    the match refuses by name and the converge changes nothing.
  run collisionRefusesTest =
    val board = Set(fabRow(1, "", 0), fabRow(2, "", 1))
    val compiled = Set(fabCompiled(0, "", 2))
    all {
      matchRelation(board, compiled)
        == MatchRefused(Set(Ambiguous({ family: Dpni, container: "t", label: "fab" }))),
      converge(compiled, board) == board,
    }

  // -- a board duplicate of a singleton family refuses even at equal config
  //    (design D4; matcher-unification): two root dpsw rows labelled "sw0" with
  //    one config, one claimant; the dpni twin of this shape binds by min id
  //    (collisionFungibleTest), the dpsw one refuses and changes nothing.
  run duplicateSingletonRefusesTest =
    val board = Set(observedObj(Dpsw, 1, "sw0", Set(), 0), observedObj(Dpsw, 2, "sw0", Set(), 0))
    val compiled = Set(compiledObj(Dpsw, "sw0", Set(), 0, ""))
    all {
      matchRelation(board, compiled)
        == MatchRefused(Set(Ambiguous({ family: Dpsw, container: "", label: "sw0" }))),
      converge(compiled, board) == board,
      planOf(Set(observedObj(Dpsw, 1, "sw0", Set(), 0)), compiled).pairs.size() == 1,
    }

  // -- fungible rung (design D5; matcher-unification): three rows of configs
  //    {0, 0, 1}, claimants of configs {1, 2}. Pass 1 defers both (mixed
  //    configs); the config rung binds the config-1 claimant to row 3; the
  //    rows left share config 0, so the other claimant binds the min id and
  //    the surplus row is removed.
  run labelFungibleRungTest =
    val board = Set(fabRow(1, "", 0), fabRow(2, "", 0), fabRow(3, "", 1))
    val compiled = Set(fabCompiled(0, "", 1), fabCompiled(1, "", 2))
    val plan = planOf(board, compiled)
    all {
      plan.pairs == Set(
        { compiled: fabCompiled(0, "", 1), id: 3 },
        { compiled: fabCompiled(1, "", 2), id: 1 }),
      plan.removed == Set(2),
      plan.created == Set(),
    }

  // -- the rename pass is bounded, not guarded (ADR-0015 d17): "new" renamed
  //    from "old" over two dpsw rows labelled "old". Stage 0 keys on the
  //    construct's name, so it stays silent; pass 2 binds the least handle and
  //    the surplus row is removed.
  run renameBoundTest =
    val board = Set(observedObj(Dpsw, 1, "old", Set(), 0), observedObj(Dpsw, 2, "old", Set(), 0))
    val compiled = Set(compiledObj(Dpsw, "new", Set(), 0, "old"))
    val plan = planOf(board, compiled)
    all {
      duplicateRefusals(board, compiled) == Set(),
      plan.renamed == Set({ compiled: compiledObj(Dpsw, "new", Set(), 0, "old"), id: 1 }),
      plan.pairs == plan.renamed,
      plan.removed == Set(2),
      converge(compiled, board) == Set(observedObj(Dpsw, 1, "new", Set(), 0)),
    }

  // A value use for every sum-type constructor in this module's imported unions
  // that is only value-constructed here (QNT404 guard; see intent/types.qnt
  // ETH_IFS and intent/refuse.qnt REFUSALS_USE).
  pure val MATCH_USE: Set[MatchVerdict] = Set(
    MatchOk({ pairs: Set(), renamed: Set(), created: Set(), removed: Set() }),
    MatchRefused(Set(Ambiguous({ family: Dpni, container: "", label: "" }))))
  pure val CLASS_USE: Set[Class] = Set(Hitless, Boundary, Disruptive)
}
