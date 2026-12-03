// The bounded edit alphabet and the random machine that steps (intent, board)
// through it (openspec change `intent-layer`, task 6.4, bead gqf.52; ADR-0015
// decisions 8-12). This is the hole-poker: a finite alphabet of edits over a
// 3-construct name pool, converges interleaved, and the four identity laws on at
// every converged state. Bounded on purpose (ADR-0015 revisit trigger: identity
// bugs live at sizes 2-3, and the rename-swap flaw was found by hand), so the
// sweep finishes in seconds.
//
// The machine strictly alternates two phases so the frame law has an honest
// before/after (decision 12): from a converged ("synced") state it PERTURBS once
// — an intent edit (Add/Remove/Rename/Swap/ConfigEdit) or a board drift — records
// the touched construct names (the edit's cone) and snapshots the pre-perturb
// board, then CONVERGES back to synced. Every law is checked in the synced state,
// where the board is a fixpoint of the current intent:
//   convergeIdempotent  — the synced board re-converges to itself.
//   frameLaw            — the synced board differs from the pre-perturb board
//                         only inside the touched cone (siblings byte-identical,
//                         ordinal renumbering notwithstanding — decision 8).
//   renameSelfNeutralizes — a re-match of the current intent consumes no rename.
//   swapCorrect         — reached whenever the swap action fires (its correctness
//                         is the same convergeIdempotent + hitless class the
//                         directed swapCorrectTest pins, intent/match.qnt).
//   matchInjective      — a re-match binds no row twice
//                         (design D3; matcher-unification, the traversal arm).
//
// Multi-valued constructs and co-location (design D3; matcher-unification): a
// dpni construct is multi-valued and may own several objects under one name
// (addForwarderPort, each wired to its own member or unwired, configs equal by
// construction), and a construct's objects may move into a tenant container
// (colocateConstruct). Edits and renames apply to every object of the construct.
// A board object's wire may drift (driftPeer, wiped or swapped with another
// object's of the same construct) so the wire disagrees with the handle order
// and the peer rung decides (design D1; matcher-unification).
// A construct may also be a dpsw or a dpdmux: a single-valued family, where each
// construct maps to exactly one board object. A dpsw stays at the root
// (design D5 row 15; matcher-unification); a dpdmux may live in a tenant
// container (design D5 row 16; matcher-unification). The board may grow an
// environment-made duplicate of such an object (duplicateRow). The match refuses
// while it stands, so the only perturbation then is the operator removing a
// duplicate (resolveDuplicate), and renameSelfNeutralizes is owed only on a board
// carrying none (design D4; matcher-unification).
//
// Two step relations share this alphabet. `step` draws from all of it and feeds
// the composite-key leg (crates/dpaa2-verify/tests/intent_key_replay.rs).
// `stepTomlSpellable` draws only what operator TOML can spell and feeds the
// parser round-trip leg (crates/dpaa2-verify/tests/intent_edit_replay.rs).
//
// Rename edits keep the input rule-(i)-clean (ADR-0015 decision 10, parsed at
// task 6.3): a plain Rename replaces old with new, so the old name is gone (no
// live construct is claimed twice); a Swap renames each of a pair to the other,
// so every `from`-target is itself renamed away — exactly the two shapes rule (i)
// admits. match may therefore assume its input is clean.
//
// Named invariants: identityLaws (convergeIdempotent, frameLaw,
//   renameSelfNeutralizes, matchInjective over every synced state; swapCorrect
//   rides the sweep as the swap action's reachable shape). Apalache-marked subset: none
//   (simulator-only, corpus-wide seal — intent/observed.qnt header).
//
// DELIBERATELY DIRECTED-ONLY (documented, never a silent gap — intent/alphabet.qnt
// coverage idiom): the ambiguity refusal (decision 11) needs TWO unanchored
// same-family objects drifted with differing configs before one converge; strict
// alternation drifts at most one construct per converge (its rows share one
// config, so the drift is repaired hitless), so ambiguity is unreachable in the sweep and
// is covered by ambiguityRefusesTest (intent/match.qnt) — a recorded unknown,
// and so is the label-collision refusal (collisionRefusesTest): the objects of a
// multi-valued construct carry equal configs by construction, so their collisions
// always take the fungible arm in the sweep; and so is the labelConfigRung
// narrowing arm (collisionConfigKeyTest): it binds a claimant to the colliding
// row of its own config, a shape the sweep's equal-config objects never present;
// exactly as intent/alphabet.qnt records wForeignAnchor.
module intent_edits {
  import types.* from "../core/types"            // Family (Dpni, Dpsw, Dpdmux)
  import intent_observed.* from "./observed"     // CompiledObject, Observed, ObservedBoard, ...
  import intent_match.* from "./match"           // matchRelation, converge, the four laws

  var intent: Set[CompiledObject]
  var board: ObservedBoard
  var phase: str            // "perturb" (synced) | "converge"
  var touched: Set[str]     // the cone of the last perturbation (decision 12)
  var preBoard: ObservedBoard  // the board before the last perturbation (frame law)

  // ---- the finite alphabet ----

  // Three construct names plus one spare rename target — enough for a swap
  // (2 names) with a third construct standing by as the frame law's untouched
  // sibling, and a spare so a lone Rename has a fresh name to move to. A
  // construct is a dpni (multi-valued) or a dpsw or dpdmux (single-valued);
  // only a dpni is ever anchored (addConstruct).
  pure val NAMES: Set[str] = Set("wan0", "e0", "lan0")
  pure val SPARE: Set[str] = Set("wan1")
  pure val ALL_NAMES: Set[str] = NAMES.union(SPARE)
  // Two real dpmac anchors and the unanchored case (empty set): anchored objects
  // match by dpmac (decision 9), unanchored by label/rename (decisions 10-11).
  pure val ANCHORS: Set[Set[int]] = Set(Set(), Set(7), Set(8))
  pure val CONFIGS: Set[int] = Set(0, 1)
  // The root and one tenant container, and two member ends a row may be wired to.
  pure val CONTAINERS: Set[str] = Set("", "t1")
  pure val PEERS: Set[str] = Set("", "m1", "m2")

  // ---- helpers over the intent set ----

  pure def intentNames(i: Set[CompiledObject]): Set[str] = i.map(c => c.name)
  pure val NO_COMPILED: CompiledObject =
    { family: Dpni, name: "", row: 0, container: "", anchor: Set(), peer: "", config: -1, from: "" }
  pure def dropName(i: Set[CompiledObject], nm: str): Set[CompiledObject] = i.filter(c => c.name != nm)

  // ---- init: empty intent, empty board, synced ----

  action init = all {
    intent' = Set(),
    board' = Set(),
    phase' = "perturb",
    touched' = Set(),
    preBoard' = Set(),
  }

  // ---- perturbations (guard phase == "perturb"); each records the cone and
  //      snapshots the pre-perturb board, then hands off to convergeStep ----

  // Add a construct (a fresh name), anchored or not, at some config. A non-empty
  // anchor must be free: two constructs sharing a dpmac is the DoubleClaimed the
  // compiler refuses upstream (intent/refuse.qnt), and the matcher's anchor rung
  // assumes anchors are unique (decision 9) — so the alphabet never mints one.
  action addConstruct = {
    nondet nm = ALL_NAMES.oneOf()
    nondet fam = Set(Dpni, Dpsw, Dpdmux).oneOf()
    nondet an = ANCHORS.oneOf()
    nondet cfg = CONFIGS.oneOf()
    all {
      phase == "perturb",
      not(intentNames(intent).contains(nm)),
      fam == Dpni or an == Set(),
      an == Set() or not(intent.exists(c => c.anchor == an)),
      intent.size() < 3,
      intent' = intent.union(Set({ family: fam, name: nm, row: 0, container: "", anchor: an, peer: "", config: cfg, from: "" })),
      touched' = Set(nm), preBoard' = board, phase' = "converge", board' = board,
    }
  }

  // Remove a declared construct.
  action removeConstruct = {
    nondet nm = ALL_NAMES.oneOf()
    all {
      phase == "perturb",
      intentNames(intent).contains(nm),
      intent' = dropName(intent, nm),
      touched' = Set(nm), preBoard' = board, phase' = "converge", board' = board,
    }
  }

  // Flip a declared construct's config (an attribute edit; CONFIGS is {0,1}).
  action editConstructConfig = {
    nondet nm = ALL_NAMES.oneOf()
    all {
      phase == "perturb",
      intentNames(intent).contains(nm),
      intent' = intent.map(c => if (c.name == nm) c.with("config", if (c.config == 0) 1 else 0) else c),
      touched' = Set(nm), preBoard' = board, phase' = "converge", board' = board,
    }
  }

  // Rename a declared construct to a fresh name, carrying its anchor and config
  // and stamping `from` = the old name (decision 10). Old is dropped, so the input
  // stays rule-(i)-clean (no live construct is claimed twice).
  action renameConstruct = {
    nondet old = ALL_NAMES.oneOf()
    nondet new = ALL_NAMES.oneOf()
    all {
      phase == "perturb",
      intentNames(intent).contains(old),
      not(intentNames(intent).contains(new)),
      old != new,
      intent' = intent.map(c => if (c.name == old) c.with("name", new).with("from", old) else c),
      touched' = Set(old, new), preBoard' = board, phase' = "converge", board' = board,
    }
  }

  // Swap two declared names in one edit (decision 10's counterexample), each
  // object keeping its own anchor and config. Every `from`-target is itself
  // renamed away, so the input stays rule-(i)-clean.
  action swapConstructs = {
    nondet n1 = ALL_NAMES.oneOf()
    nondet n2 = ALL_NAMES.oneOf()
    all {
      phase == "perturb",
      intentNames(intent).contains(n1),
      intentNames(intent).contains(n2),
      n1 != n2,
      intent' = intent.map(c =>
        if (c.name == n1) c.with("name", n2).with("from", n1)
        else if (c.name == n2) c.with("name", n1).with("from", n2)
        else c),
      touched' = Set(n1, n2), preBoard' = board, phase' = "converge", board' = board,
    }
  }

  // Add a forwarder port to a declared unanchored dpni construct: one more object
  // with its own member end (design D5 row 8; matcher-unification). It keeps the
  // construct's name, container, and config, takes the next row number, and holds
  // a member end no other object holds (one wired end holds one object) or none.
  action addForwarderPort = {
    nondet nm = ALL_NAMES.oneOf()
    nondet pr = PEERS.oneOf()
    all {
      phase == "perturb",
      intent.exists(c => c.name == nm and c.anchor == Set() and c.family == Dpni),
      pr == "" or not(intent.exists(c => c.peer == pr)),
      intent.size() < 4,
      val rows = intent.filter(c => c.name == nm)
      val top = rows.fold(0, (m, c) => if (c.row > m) c.row else m)
      val c0 = rows.fold(NO_COMPILED, (acc, c) => if (c.row == top) c else acc)
      intent' = intent.union(Set(c0.with("row", top + 1).with("peer", pr))),
      touched' = Set(nm), preBoard' = board, phase' = "converge", board' = board,
    }
  }

  // Move every object of a declared unanchored construct into another container,
  // beside whatever already lives there. A dpsw never moves: it lives at the root
  // (design D5 row 15; matcher-unification); a dpdmux may
  // (design D5 row 16; matcher-unification).
  action colocateConstruct = {
    nondet nm = ALL_NAMES.oneOf()
    nondet k = CONTAINERS.oneOf()
    all {
      phase == "perturb",
      intent.exists(c => c.name == nm and c.anchor == Set() and c.family != Dpsw and c.container != k),
      intent' = intent.map(c => if (c.name == nm) c.with("container", k) else c),
      touched' = Set(nm), preBoard' = board, phase' = "converge", board' = board,
    }
  }

  // Wipe one board object's label (a firmware reset / never-written label): the
  // drift decision 9 repairs by set-label. The cone is the object's OLD label, so
  // the repair lands inside the cone and the frame law holds.
  action driftLabel = {
    nondet nm = ALL_NAMES.oneOf()
    all {
      phase == "perturb",
      board.exists(o => o.label == nm),
      board' = board.map(o => if (o.label == nm) o.with("label", "") else o),
      touched' = Set(nm), preBoard' = board, phase' = "converge",
      intent' = intent,
    }
  }

  // Wipe one board row's wire, or swap the wires of two rows, of one construct.
  // The cone is that construct's rows; converge reasserts the intended peers.
  action driftPeer = {
    nondet nm = ALL_NAMES.oneOf()
    nondet swap = Set(true, false).oneOf()
    val rows = board.filter(o => o.label == nm and o.label != "")
    nondet a = rows.oneOf()
    nondet b = rows.oneOf()
    all {
      phase == "perturb",
      a.peer != "",
      swap implies (a.id != b.id and a.peer != b.peer),
      board' = board.map(o =>
        if (swap and o.id == a.id) o.with("peer", b.peer)
        else if (swap and o.id == b.id) o.with("peer", a.peer)
        else if (not(swap) and o.id == a.id) o.with("peer", "")
        else o),
      touched' = Set(nm), preBoard' = board, phase' = "converge",
      intent' = intent,
    }
  }

  // Copy one labelled singleton-family board row under a fresh handle: a
  // duplicate the environment made (hand-run restool, a DPL reload). The cone is
  // its label; the converge refuses and leaves the board as it stands.
  action duplicateRow = {
    nondet o = board.filter(o => SINGLETON_FAMILIES.contains(o.family) and o.label != "").oneOf()
    all {
      phase == "perturb",
      board' = board.union(Set(o.with("id", maxId(board) + 1))),
      touched' = Set(o.label), preBoard' = board, phase' = "converge",
      intent' = intent,
    }
  }

  // Two board rows of one singleton family share a (container, label).
  pure def boardDuplicate(b: ObservedBoard): bool =
    b.exists(x => b.exists(y => x.id != y.id and SINGLETON_FAMILIES.contains(x.family)
      and x.family == y.family and x.container == y.container and x.label == y.label and x.label != ""))

  // The operator removes one row of a duplicate the refusal named; the cone is
  // its label.
  action resolveDuplicate = {
    nondet o = board.filter(o => board.exists(p => p.id != o.id and SINGLETON_FAMILIES.contains(o.family)
      and p.family == o.family and p.container == o.container and p.label == o.label)).oneOf()
    all {
      phase == "perturb",
      board' = board.exclude(Set(o)),
      touched' = Set(o.label), preBoard' = board, phase' = "converge",
      intent' = intent,
    }
  }

  // ---- convergence (guard phase == "converge"): apply the plan, back to synced ----

  action convergeStep = all {
    phase == "converge",
    board' = converge(intent, board),
    phase' = "perturb",
    intent' = intent, touched' = touched, preBoard' = preBoard,
  }

  action step = any {
    all {
      not(boardDuplicate(board)),
      any {
        addConstruct, removeConstruct, editConstructConfig, renameConstruct, swapConstructs,
        addForwarderPort, colocateConstruct, driftLabel, driftPeer, duplicateRow,
      },
    },
    resolveDuplicate, convergeStep,
  }

  // Add a dpni at the root, unwired, as row 0, anchored or not; otherwise the
  // guards of addConstruct.
  action addSpellableConstruct = {
    nondet nm = ALL_NAMES.oneOf()
    nondet an = ANCHORS.oneOf()
    nondet cfg = CONFIGS.oneOf()
    all {
      phase == "perturb",
      not(intentNames(intent).contains(nm)),
      an == Set() or not(intent.exists(c => c.anchor == an)),
      intent.size() < 3,
      intent' = intent.union(Set({ family: Dpni, name: nm, row: 0, container: "", anchor: an, peer: "", config: cfg, from: "" })),
      touched' = Set(nm), preBoard' = board, phase' = "converge", board' = board,
    }
  }

  // Everything operator TOML can spell: an anchored dpni at the root is a port
  // (design D5 row 1; matcher-unification), an unanchored unwired dpni at the root
  // is a cross-connect end (design D5 row 3; matcher-unification).
  // `pnpm model:freeze-edits` selects this step with `--step`, so the parser
  // round-trip leg (crates/dpaa2-verify/tests/intent_edit_replay.rs) is fed only
  // what it can carry.
  action stepTomlSpellable = any {
    addSpellableConstruct, removeConstruct, editConstructConfig, renameConstruct,
    swapConstructs, driftLabel, convergeStep,
  }

  // ---- the rung: the four identity laws over every synced state ----

  val identityLaws = (phase == "perturb") implies and {
    convergeIdempotent(intent, board),
    frameLaw(preBoard, board, touched),
    boardDuplicate(board) or renameSelfNeutralizes(intent, board),
    matchInjective(intent, board),
  }

  // ---- coverage witnesses (task 6.4) ----
  // One named predicate per interesting shape, counted by `pnpm model:coverage`.
  // A witness at 0 traces is a recorded unknown, never a silent gap
  // (intent/alphabet.qnt idiom). Law-shape witnesses stand for the laws being
  // exercised on a non-trivial state, since the laws themselves hold everywhere.

  val wSynced = phase == "perturb"
  val wIntentTwo = intent.size() >= 2
  val wIntentThree = intent.size() == 3
  val wBoardTwo = board.size() >= 2
  val wAnchoredPresent = intent.exists(c => c.anchor != Set())
  val wUnanchoredPresent = intent.exists(c => c.anchor == Set())
  val wRenamePresent = intent.exists(c => c.from != "")
  // A swap is in flight: two constructs each renamed from the other's name.
  val wSwapPresent =
    intent.exists(a => intent.exists(b =>
      a.name != b.name and a.from == b.name and b.from == a.name))
  val wDriftPresent = board.exists(o => o.label == "")
  // A multi-valued construct owns two or more objects under one name.
  val wMultiValuedPresent =
    intent.exists(a => intent.exists(b => a.name == b.name and a.row != b.row))
  // Two objects of one multi-valued construct are both wired, each to its own
  // member end.
  val wMultiValuedWired =
    intent.exists(a => intent.exists(b =>
      a.name == b.name and a.row != b.row and a.peer != "" and b.peer != ""))
  // Two different constructs share a tenant container.
  val wColocatedPresent =
    intent.exists(a => intent.exists(b =>
      a.name != b.name and a.container == b.container and a.container != ""))
  // The board has settled a multi-valued construct: two objects carrying one label.
  val wMultiValuedOnBoard =
    board.exists(a => board.exists(b => a.id != b.id and a.label == b.label and a.label != ""))
  // A board row's wire disagrees with every row of its construct in its container:
  // a drifted wire the converge must reassert.
  val wPeerDrift =
    board.exists(o => o.label != ""
      and intent.exists(c => c.name == o.label and c.container == o.container)
      and not(intent.exists(c => c.name == o.label and c.container == o.container and c.peer == o.peer)))
  // A claimed singleton-family label sits on two board rows: the match refuses.
  val wBoardDuplicate = duplicateRefusals(board, intent) != Set()
  // The board carries a name no intent construct claims yet, or vice versa — a
  // create/remove is pending (a disruptive converge is reachable).
  val wPendingCreate =
    intent.exists(c => c.anchor != Set() and not(board.exists(o => o.anchor == c.anchor)))
  val wPendingRemove =
    board.exists(o => not(intentNames(intent).contains(o.label)) and o.label != "")

  // A value use for every state var's element type reached only here.
  pure val EDIT_USE: Set[str] = ALL_NAMES
}
