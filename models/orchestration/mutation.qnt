// The mutation (object-mutations design D2; object-mutations design D5): the library
// reads one object, issues its verb's acts in order, checks each accepted act against the
// board, stops at the first failed act without undoing anything, reads the object again, and
// judges the two reads.
//
// An accepted act is not done until the board shows it: an accepted act the board does not
// show, or whose check read cannot be taken, fails that act. Create and destroy leave their
// check to the verdict, which judges presence. Where a verb's acts must follow an order, the
// verb's act list states it, and each act waits for the one before it to be shown.
//
// It states the board as the mutation meets it (ADR-0003; ADR-0009):
// - the firmware's answer and its effect vary independently: a refused act may still change
//   the object, and an accepted act may leave it as it was;
// - an outside event may change the object between the two reads; the verdict then reports a
//   change and claims no cause;
// - the read after may fail.
//
// It is not the intent pipeline (pipeline.qnt) and holds no family, container or port. The one
// object stands for what the verb reads: a create reads its container before the act and the
// new object after it, and the model folds both into one reading, since `judge` only looks at
// presence and equality. Several outside events compose into one, since the effect domain is
// every reading.
//
// `judge` is the pure verdict; its Rust image is `judge` in
// crates/dpaa2-tools/src/orchestration/mutation/verdict.rs, and
// crates/dpaa2-verify/tests/mutation_replay.rs re-derives every frozen verdict through it
// (`pnpm model:freeze-mutation`). A failed read before is no verdict: the mutation returns it
// as its own error, so the model starts from a read before that was taken.
//
// Simulate bounds: the longest mutation is seven steps (read before, a create, a label and a
// plug with their checks, read after); one more step admits an outside event at any point
// between the reads, so `--max-steps=8`.
//
// Named invariants (models/COVERAGE.md, "Mutation" section):
//   exitThreeOnlyUnchanged; noActAfterFailure; onlyTheVerbsActsOnce; noActWhenAbsent;
//   doneOnlyWhenAccepted; noActWhileUnchecked; actsInRequiredOrder; selfApplication. The Apalache rung is not run on this model.
module mutation {
  // One read of the object: not listed, or held with a value.
  type Reading = Missing | Held(int)
  // What a verb expects of presence in the read after.
  type Expectation = ShowsHeld | ShowsMissing | ShowsEither
  // The acts' result: all accepted, or the named act failed and the mutation stopped there.
  type ActsResult = AllAccepted | ActFailed(str)
  // A read after that was not taken carries an abstract token for why.
  type AfterRead = Taken(Reading) | NotTaken(str)
  // What an act asks the board to show after it; create and destroy leave it to the verdict,
  // which judges presence through `Expectation`.
  // NotReadable: no backend reads it back: accepted is all the mutation can say of this act.
  type Check = Shows(Reading) | LeftToVerdict | NotReadable

  type Verdict =
    | Done(Reading)
    | Contradicted(Reading)
    | Absent
    | RefusedUnchanged({ act: str, after: Reading })
    | FailedChanged({ act: str, before: Reading, after: Reading })
    | Unreadable({ acts: ActsResult, read: str })

  type Phase = ReadingBefore | Acting | Checking | ReadingAfter | Judged(Verdict)

  // Act names follow ActVerb::as_str in crates/dpaa2-api/src/contract/act.rs.
  type Act = { name: str, check: Check }
  type Verb = { name: str, acts: List[Act], expectation: Expectation }

  pure val CREATE: Verb = {
    name: "create", acts: [{ name: "create", check: LeftToVerdict }], expectation: ShowsHeld,
  }
  // A create whose backend act leaves the object unlabelled and unplugged, for a family with no
  // endpoint (ADR-0030). Required order: the create, then the label, then the plug, since both
  // need the created object (object-mutations design D3).
  pure val CREATE_LABELLED_PLUGGED: Verb = {
    name: "create-labelled-plugged",
    acts: [
      { name: "create", check: LeftToVerdict },
      { name: "config", check: Shows(Held(2)) },
      { name: "assign", check: Shows(Held(3)) },
    ],
    expectation: ShowsHeld,
  }
  pure val DESTROY: Verb = {
    name: "destroy", acts: [{ name: "destroy", check: LeftToVerdict }], expectation: ShowsMissing,
  }
  pure val CONFIG: Verb = {
    name: "config", acts: [{ name: "config", check: Shows(Held(2)) }], expectation: ShowsEither,
  }
  // The container's VFIO bind. Required order: the driver override, then the bind
  // (object-mutations design D4).
  pure val VFIO_BIND: Verb = {
    name: "vfio-bind",
    acts: [{ name: "config", check: Shows(Held(2)) }, { name: "bind", check: Shows(Held(3)) }],
    expectation: ShowsEither,
  }
  // A plugging connect. Required order: the plug, then the connect (object-mutations design D3).
  pure val CONNECT: Verb = {
    name: "connect",
    acts: [{ name: "assign", check: Shows(Held(2)) }, { name: "connect", check: Shows(Held(3)) }],
    expectation: ShowsEither,
  }
  // A container's lock: no backend reads it back.
  pure val LOCK: Verb = {
    name: "lock", acts: [{ name: "config", check: NotReadable }], expectation: ShowsEither,
  }
  pure val VERBS: Set[Verb] =
    Set(CREATE, CREATE_LABELLED_PLUGGED, DESTROY, CONFIG, VFIO_BIND, CONNECT, LOCK)

  pure val READINGS: Set[Reading] = Set(Missing, Held(1), Held(2), Held(3))
  pure val EXPECTATIONS: Set[Expectation] = Set(ShowsHeld, ShowsMissing, ShowsEither)
  pure val ACT_NAMES: Set[str] = Set("create", "destroy", "config", "bind", "assign", "connect")
  pure val READ_FAILURE: str = "read failed"

  pure def actNames(command: Verb): List[str] = command.acts.foldl([], (l, a) => l.append(a.name))

  pure def contradicts(after: Reading, expectation: Expectation): bool = match expectation {
    | ShowsHeld => after == Missing
    | ShowsMissing => after != Missing
    | ShowsEither => false
  }

  // The verdict (object-mutations design D5).
  pure def judge(before: Reading, acts: ActsResult, after: AfterRead, expectation: Expectation): Verdict =
    if (before == Missing) Absent
    else match after {
      | NotTaken(why) => Unreadable({ acts: acts, read: why })
      | Taken(read) => match acts {
        | AllAccepted => if (contradicts(read, expectation)) Contradicted(read) else Done(read)
        | ActFailed(act) =>
          if (read == before) RefusedUnchanged({ act: act, after: read })
          else FailedChanged({ act: act, before: before, after: read })
      }
    }

  pure def caseName(verdict: Verdict): str = match verdict {
    | Done(_) => "Done"
    | Contradicted(_) => "Contradicted"
    | Absent => "Absent"
    | RefusedUnchanged(_) => "RefusedUnchanged"
    | FailedChanged(_) => "FailedChanged"
    | Unreadable(_) => "Unreadable"
  }

  var board: Reading
  var verb: Verb
  var phase: Phase
  var before: Reading
  var sent: List[str]
  var acts: ActsResult
  // The acts accepted and shown, or accepted and left to the verdict, in the order sent.
  var settled: List[str]
  // The last check's read: what it found, or why it was not taken; empty before any check.
  var checkRead: AfterRead
  var after: AfterRead

  // The verdict's case name once judged, empty before.
  val judged: str = match phase {
    | Judged(verdict) => caseName(verdict)
    | _ => ""
  }

  action initWith(command: Verb, object: Reading): bool = all {
    board' = object,
    verb' = command,
    phase' = ReadingBefore,
    before' = Missing,
    sent' = [],
    acts' = AllAccepted,
    settled' = [],
    checkRead' = NotTaken(""),
    // Not yet read: the token is empty until the read after.
    after' = NotTaken(""),
  }

  action init = nondet command = VERBS.oneOf() nondet object = READINGS.oneOf() initWith(command, object)

  // An absent object is judged at once: no act is sent and no read after is taken.
  action readBefore: bool = all {
    phase == ReadingBefore,
    before' = board,
    phase' = if (board == Missing) Judged(judge(board, acts, after, verb.expectation)) else Acting,
    board' = board, verb' = verb, sent' = sent, acts' = acts,
    settled' = settled, checkRead' = checkRead, after' = after,
  }

  // An accepted act waits for its check; one left to the verdict or not readable is settled at
  // once.
  action issue(act: Act, accepted: bool, effect: Reading): bool = all {
    sent' = sent.append(act.name),
    board' = effect,
    acts' = if (accepted) AllAccepted else ActFailed(act.name),
    val settledAtOnce = act.check == LeftToVerdict or act.check == NotReadable
    all {
      settled' = if (accepted and settledAtOnce) settled.append(act.name) else settled,
      phase' =
        if (not(accepted)) ReadingAfter
        else if (not(settledAtOnce)) Checking
        else if (sent.length() + 1 < verb.acts.length()) Acting
        else ReadingAfter,
    },
    verb' = verb, before' = before, checkRead' = checkRead, after' = after,
  }

  // The next act of the verb; the answer and the effect are chosen independently.
  action actAt(accepted: bool, effect: Reading): bool = all {
    phase == Acting,
    issue(verb.acts[sent.length()], accepted, effect),
  }

  // The check of the last accepted act: taken or not; a check not taken, or one that finds the
  // board differing from what the act asks, fails the act and the mutation stops there.
  action checkAt(taken: bool): bool = all {
    phase == Checking,
    val act = verb.acts[sent.length() - 1]
    val shown = taken and act.check == Shows(board)
    all {
      checkRead' = if (taken) Taken(board) else NotTaken(READ_FAILURE),
      acts' = if (shown) acts else ActFailed(act.name),
      settled' = if (shown) settled.append(act.name) else settled,
      phase' = if (shown and sent.length() < verb.acts.length()) Acting else ReadingAfter,
    },
    board' = board, verb' = verb, before' = before, sent' = sent, after' = after,
  }

  action environmentAt(effect: Reading): bool = all {
    phase == Acting or phase == Checking or phase == ReadingAfter,
    effect != board,
    board' = effect,
    verb' = verb, phase' = phase, before' = before, sent' = sent, acts' = acts,
    settled' = settled, checkRead' = checkRead, after' = after,
  }

  action readAfterAt(taken: bool): bool = all {
    phase == ReadingAfter,
    val read = if (taken) Taken(board) else NotTaken(READ_FAILURE)
    all {
      after' = read,
      phase' = Judged(judge(before, acts, read, verb.expectation)),
      board' = board, verb' = verb, before' = before, sent' = sent, acts' = acts,
      settled' = settled, checkRead' = checkRead,
    },
  }

  action idle: bool = all {
    judged != "",
    board' = board, verb' = verb, phase' = phase, before' = before, sent' = sent, acts' = acts,
    settled' = settled, checkRead' = checkRead, after' = after,
  }

  action step = any {
    readBefore,
    nondet accepted = Set(true, false).oneOf() nondet effect = READINGS.oneOf() actAt(accepted, effect),
    nondet taken = Set(true, false).oneOf() checkAt(taken),
    nondet effect = READINGS.oneOf() environmentAt(effect),
    nondet taken = Set(true, false).oneOf() readAfterAt(taken),
    idle,
  }

  // (a) A verdict that exits 3 holds only when no act was sent or the two reads are equal.
  val exitThreeOnlyUnchanged: bool = match phase {
    | Judged(verdict) => match verdict {
      | Absent => sent == []
      | RefusedUnchanged(_) => after == Taken(before)
      | _ => true
    }
    | _ => true
  }

  // (b) No act is issued after a failed act: the failed act is the last one sent.
  val noActAfterFailure: bool = match acts {
    | AllAccepted => true
    | ActFailed(act) => sent.length() > 0 and sent[sent.length() - 1] == act
  }

  // (c) The acts sent are a prefix of the verb's own acts, so none repeats and no inverse act
  // is ever sent.
  val onlyTheVerbsActsOnce: bool =
    sent.length() <= verb.acts.length() and actNames(verb).slice(0, sent.length()) == sent

  // (d) No act is sent when the read before found the object absent.
  val noActWhenAbsent: bool = phase == ReadingBefore or before != Missing or sent == []

  // (e) Done only when every act was accepted, every checked act's check was taken and found
  // the board showing what the act asked, the read after was taken and it does not contradict
  // the verb.
  val doneOnlyWhenAccepted: bool = judged != "Done" or and {
    acts == AllAccepted,
    sent == actNames(verb),
    settled == sent,
    match after {
      | Taken(read) => not(contradicts(read, verb.expectation))
      | NotTaken(_) => false
    },
  }

  // (f) Self-application: a read judged against itself after a failed act is refused and
  // unchanged.
  pure val selfApplication: bool = READINGS.exclude(Set(Missing)).forall(read =>
    ACT_NAMES.forall(act => EXPECTATIONS.forall(expectation =>
      judge(read, ActFailed(act), Taken(read), expectation) == RefusedUnchanged({ act: act, after: read }))))

  // (g) No act is issued while an accepted act is unchecked: while acting, every act sent is
  // settled.
  val noActWhileUnchecked: bool = phase != Acting or settled == sent

  // (h) The required order: an act is sent only after every act before it in the verb's list
  // was accepted and, where checked, shown.
  val actsInRequiredOrder: bool = sent.indices().forall(i =>
    i + 1 == sent.length() or (i < settled.length() and settled[i] == sent[i]))

  val mutationInvariants: bool = and {
    exitThreeOnlyUnchanged,
    noActAfterFailure,
    onlyTheVerbsActsOnce,
    noActWhenAbsent,
    doneOnlyWhenAccepted,
    noActWhileUnchecked,
    actsInRequiredOrder,
    selfApplication,
  }

  // Witnesses: each verdict case, a second and a third act sent, an act accepted and not shown, and a check
  // not taken, are reachable.
  val wDone: bool = judged == "Done"
  val wContradicted: bool = judged == "Contradicted"
  val wAbsent: bool = judged == "Absent"
  val wRefusedUnchanged: bool = judged == "RefusedUnchanged"
  val wFailedChanged: bool = judged == "FailedChanged"
  val wUnreadable: bool = judged == "Unreadable"
  val wSecondActSent: bool = sent.length() == 2
  val wThirdActSent: bool = sent.length() == 3
  val wAcceptedNotShown: bool = match checkRead {
    | Taken(_) => acts != AllAccepted
    | NotTaken(_) => false
  }
  val wCheckNotTaken: bool = checkRead == NotTaken(READ_FAILURE)

  run doneTest =
    initWith(CREATE, Held(1)).then(readBefore).then(actAt(true, Held(2))).then(readAfterAt(true))
      .expect(mutationInvariants and phase == Judged(Done(Held(2))))

  // A destroy accepted while the object stays listed.
  run contradictedTest =
    initWith(DESTROY, Held(1)).then(readBefore).then(actAt(true, Held(1))).then(readAfterAt(true))
      .expect(mutationInvariants and phase == Judged(Contradicted(Held(1))))

  run absentTest =
    initWith(CONFIG, Missing).then(readBefore)
      .expect(mutationInvariants and phase == Judged(Absent) and sent == [])

  run refusedUnchangedTest =
    initWith(CONFIG, Held(1)).then(readBefore).then(actAt(false, Held(1))).then(readAfterAt(true))
      .expect(mutationInvariants and phase == Judged(RefusedUnchanged({ act: "config", after: Held(1) })))

  run failedChangedTest =
    initWith(CONFIG, Held(1)).then(readBefore).then(actAt(false, Held(2))).then(readAfterAt(true))
      .expect(mutationInvariants
        and phase == Judged(FailedChanged({ act: "config", before: Held(1), after: Held(2) })))

  run unreadableTest =
    initWith(CONFIG, Held(1)).then(readBefore).then(actAt(true, Held(2))).then(checkAt(true))
      .then(readAfterAt(false))
      .expect(mutationInvariants and phase == Judged(Unreadable({ acts: AllAccepted, read: READ_FAILURE })))

  run unreadableAfterFailureTest =
    initWith(CONFIG, Held(1)).then(readBefore).then(actAt(false, Held(1))).then(readAfterAt(false))
      .expect(mutationInvariants and phase == Judged(Unreadable({ acts: ActFailed("config"), read: READ_FAILURE })))

  // A refused destroy whose object is gone anyway (ADR-0009).
  run refusedButChangedTest =
    initWith(DESTROY, Held(1)).then(readBefore).then(actAt(false, Missing)).then(readAfterAt(true))
      .expect(mutationInvariants
        and phase == Judged(FailedChanged({ act: "destroy", before: Held(1), after: Missing })))

  // An accepted act the board does not show fails: the check decides, not the answer.
  run acceptedUnchangedTest =
    initWith(CONFIG, Held(1)).then(readBefore).then(actAt(true, Held(1))).then(checkAt(true))
      .then(readAfterAt(true))
      .expect(mutationInvariants
        and phase == Judged(RefusedUnchanged({ act: "config", after: Held(1) })))

  // A check whose read cannot be taken fails the act, whatever the act changed.
  run checkNotTakenTest =
    initWith(CONFIG, Held(1)).then(readBefore).then(actAt(true, Held(2))).then(checkAt(false))
      .then(readAfterAt(true))
      .expect(mutationInvariants and checkRead == NotTaken(READ_FAILURE)
        and phase == Judged(FailedChanged({ act: "config", before: Held(1), after: Held(2) })))

  // An outside event between an act and its check: the check sees the board, not the act.
  run outsideEventBeforeCheckTest =
    initWith(CONFIG, Held(1)).then(readBefore).then(actAt(true, Held(2)))
      .then(environmentAt(Held(3))).then(checkAt(true)).then(readAfterAt(true))
      .expect(mutationInvariants
        and phase == Judged(FailedChanged({ act: "config", before: Held(1), after: Held(3) })))

  // An override the board does not show sends no bind.
  run overrideNotShownTest =
    initWith(VFIO_BIND, Held(1)).then(readBefore).then(actAt(true, Held(1))).then(checkAt(true))
      .then(readAfterAt(true))
      .expect(mutationInvariants and sent == ["config"]
        and phase == Judged(RefusedUnchanged({ act: "config", after: Held(1) })))

  // A plug the board does not show sends no connect.
  run plugNotShownTest =
    initWith(CONNECT, Held(1)).then(readBefore).then(actAt(true, Held(1))).then(checkAt(true))
      .then(readAfterAt(true))
      .expect(mutationInvariants and sent == ["assign"]
        and phase == Judged(RefusedUnchanged({ act: "assign", after: Held(1) })))

  // An attribute no backend reads back: accepted with no visible effect is done.
  run notReadableTest =
    initWith(LOCK, Held(1)).then(readBefore).then(actAt(true, Held(1))).then(readAfterAt(true))
      .expect(mutationInvariants and after == Taken(before) and phase == Judged(Done(Held(1))))

  // Self-application of the check: on a board that already shows what the verb asks, an
  // accepted act with no effect is shown, and the mutation is done with equal reads.
  run alreadyShownFixpointTest =
    initWith(CONFIG, Held(2)).then(readBefore).then(actAt(true, Held(2))).then(checkAt(true))
      .then(readAfterAt(true))
      .expect(mutationInvariants and after == Taken(before) and phase == Judged(Done(Held(2))))

  // A refused act that changed nothing, and an outside event between the reads: the verdict
  // reports the change and claims no cause.
  run outsideEventTest =
    initWith(CONFIG, Held(1)).then(readBefore).then(actAt(false, Held(1))).then(environmentAt(Held(2)))
      .then(readAfterAt(true))
      .expect(mutationInvariants
        and phase == Judged(FailedChanged({ act: "config", before: Held(1), after: Held(2) })))

  run firstActFailsTest =
    initWith(VFIO_BIND, Held(1)).then(readBefore).then(actAt(false, Held(1))).then(readAfterAt(true))
      .expect(mutationInvariants and sent == ["config"]
        and phase == Judged(RefusedUnchanged({ act: "config", after: Held(1) })))

  // The second act fails and the first act's effect stands.
  run secondActFailsTest =
    initWith(VFIO_BIND, Held(1)).then(readBefore).then(actAt(true, Held(2))).then(checkAt(true))
      .then(actAt(false, Held(2))).then(readAfterAt(true))
      .expect(mutationInvariants and sent == ["config", "bind"]
        and phase == Judged(FailedChanged({ act: "bind", before: Held(1), after: Held(2) })))

  // A create that labels and plugs: each act after the create waits for the one before it.
  run labelledPluggedCreateTest =
    initWith(CREATE_LABELLED_PLUGGED, Held(1)).then(readBefore).then(actAt(true, Held(1)))
      .then(actAt(true, Held(2))).then(checkAt(true)).then(actAt(true, Held(3))).then(checkAt(true))
      .then(readAfterAt(true))
      .expect(mutationInvariants and sent == ["create", "config", "assign"]
        and phase == Judged(Done(Held(3))))

  // A label the board does not show sends no plug; the created object stands.
  run createdLabelNotShownTest =
    initWith(CREATE_LABELLED_PLUGGED, Held(1)).then(readBefore).then(actAt(true, Held(2)))
      .then(actAt(true, Held(1))).then(checkAt(true)).then(readAfterAt(true))
      .expect(mutationInvariants and sent == ["create", "config"]
        and phase == Judged(RefusedUnchanged({ act: "config", after: Held(1) })))

  // A plug the board does not show fails the plug; the labelled object stands.
  run createdPlugNotShownTest =
    initWith(CREATE_LABELLED_PLUGGED, Held(1)).then(readBefore).then(actAt(true, Held(1)))
      .then(actAt(true, Held(2))).then(checkAt(true)).then(actAt(true, Held(2))).then(checkAt(true))
      .then(readAfterAt(true))
      .expect(mutationInvariants and sent == ["create", "config", "assign"]
        and phase == Judged(FailedChanged({ act: "assign", before: Held(1), after: Held(2) })))

  run selfApplicationTest =
    initWith(VFIO_BIND, Held(2)).then(readBefore).then(actAt(true, Held(2))).then(checkAt(true))
      .then(actAt(false, Held(2))).then(readAfterAt(true))
      .expect(selfApplication and phase == Judged(RefusedUnchanged({ act: "bind", after: Held(2) })))
}
