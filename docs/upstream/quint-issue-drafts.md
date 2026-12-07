# Quint issue drafts (quint-co/quint)

Drafts of issues for the quint repository. Each is written to be filed as it
stands. Status legend: **candidate** = not yet filed; **filed** = submitted
(link it when it happens). A repro marked *verified* was run as written on the
stated versions; one marked *sketch* must be re-run before filing.

## 1. Comment for quint issue 1800: qualified names fail under `quint verify` with no `export`, also through an instance

Status: candidate, as a comment on quint-co/quint issue 1800 ("Name
resolution error with `verify`"), not a new issue. Repro: verified on quint
0.35.0 (npm), Apalache 0.62.4, Linux x86_64. It adds two facts to that issue:
no module uses `export`, and the failure also shows through a parameterised
instance, where the error reads "Internal error while flattening".

A module that reaches another module only through qualified references
(`import m from "./m"`, then `m::judge(...)`) typechecks, runs and tests. Once
that module is instantiated with a parameter (`import inner(N = 1) as i`),
`quint verify` on the instantiating module fails in the flattener before
Apalache starts. `quint typecheck` and `quint run` on the same module succeed.

```quint
// m.qnt
module m {
  type Cfg = { n: int, tag: str }
  type Verdict = Accepted | Refused(int)
  pure val zero: int = 0
  pure def bump(x: int): int = x + 1
  pure def judge(c: Cfg): Verdict = if (c.n > 0) Accepted else Refused(c.n)
}

// inner.qnt
module inner {
  import m from "./m"
  const N: int
  var s: m::Verdict
  action init = s' = m::judge({ n: N, tag: "i" })
  action step = s' = m::Refused(m::bump(m::zero))
  val inv = match s { | Accepted => true | Refused(k) => k >= m::zero - N }
}

// outer.qnt
module outer {
  import inner(N = 1) as i from "./inner"
  action init = i::init
  action step = i::step
  val inv = i::inv
}
```

```
$ quint typecheck outer.qnt        # ok
$ quint run outer.qnt --invariant=inv   # ok
$ quint verify outer.qnt --invariant=inv --max-steps=1
Error: Internal error while flattening [QNT404] Name 'outer::i::m::judge' not found,
[QNT404] Name 'outer::i::m::bump' not found,[QNT404] Name 'outer::i::m::zero' not found,
[QNT404] Name 'outer::i::m::zero' not found
```

Observed variants, all with the same failure:

- the instance is star-imported (`import inner(N = 2).*`): the names read
  `outer2::inner::m::judge`;
- the inner import is spelled `import m as m from "./m"`;
- the qualified references sit one module further down: the instantiated
  module star-imports a module `mid`, and `mid` is the one that writes
  `m::judge`.

It does not fail when `inner` has no parameter (`pure val N: int = 3` and
`import inner as i`): the same qualified references then verify.

On a larger spec the same failure shows with no instance in the tree: a module
that star-imported a shared types module is changed to `import types` with
`types::Name` references, and `quint verify` reports
`[QNT404] Type alias 'Family' not found` inside the types module, at a type
whose own body names `Family`. Another module with the same change and the
same `types::Name` references verifies. No small repro of this case exists
yet.

Expected: the verify path resolves a qualified name as the typechecker and the
simulator do. Today a spec must keep star imports to be verified, so two
modules that define the same name cannot both be star-imported by a third.

## 2. veil backend: same-named types from different modules collide in the Lean embedding

Status: candidate. Repro: sketch. Environment for drafts 2 to 4: quint 0.35.0
(npm), `--backend=veil`, Veil pinned verse-lab/veil@5744772, Lean 4.35.0,
Linux x86_64.

**Title:** veil backend: type-correct spec rejected — same-named types from
different modules collide in the Lean embedding

Two modules each define a type named `T` — one a record, one a sum. Quint
namespaces them and `typecheck` passes, but the Lean embedding resolves values
of the record type to the sum type and elaboration fails with
`Invalid field ... The environment does not contain Sum_....<field>` and
`has type T but is expected to have type Sum_...`. The run ends with "Veil
could not build a model checker for the spec".

Repro sketch: module `a` with `type T = { x: int }` and a state variable of
type `T`; module `b` with `type T = A | B`; a main module importing both and
updating the record variable. `quint verify --backend=veil --max-steps=1`.

Expected: module-qualified (or uniquely mangled) type names in the embedding.

## 3. veil backend: equal record types become distinct Lean structures that do not unify

Status: candidate. Repro: sketch.

**Title:** veil backend: structural record types nominalized inconsistently —
`Rec_cfgN` vs `Rec_cfg` application type mismatches

On a larger spec (a pure compiler over records and sums), the embedding mints
`Rec_cfg1`/`Rec_cfg2`/`Rec_cfg3` alongside `Rec_cfg` for structurally equal
record literals and fails 89 elaborations with application type mismatches,
e.g. `{ cfg := ... } has type Rec_cfg1 but is expected to have type Rec_cfg`;
two distinct sum types are likewise conflated in one constructor application.
Quint's own typechecker accepts the spec; the same spec's translation and
elaboration completes in about 1 min at 2.4 GB, so this is a unification
defect, not scale.

Repro sketch: two functions in different modules each returning the same
record shape `{ cfg: int }`, both results passed to one constructor
`C({ cfg: int })`. Expected: structural nominalization, so equal record types
map to one Lean structure.

## 4. veil backend `--inductive-invariant`: whole-record state assignment is rejected

Status: candidate. Repro: sketch.

**Title:** veil backend --inductive-invariant: "assigning a value of a
different shape to s is not supported" for record-typed state variables

A single state variable holding a record, updated whole
(`s' = { ...record literal... }` or `s' = s.with("field", v)`) — the standard
Quint idiom for machine state — is rejected by the inductive/SMT path before
any solving, with the error in the title. Ask: support record-typed state
variables in the SMT encoding (projecting fields to per-field SMT variables),
or document the limitation and its intended workaround; today it excludes any
spec in the one-state-record style from `--inductive-invariant` and
`--symbolic`.
