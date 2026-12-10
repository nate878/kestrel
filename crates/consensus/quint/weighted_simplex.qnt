// -*- mode: Bluespec; -*-
// Weighted Simplex with locally assembled certificates (consensus spec, M1–M4).
//
// A small model, not a full one. It checks two things:
//   1. the committee lemmas behind Patch 1 (pure arithmetic over every subset);
//   2. Simplex safety when every certificate is assembled locally from votes
//      weighed by stake (Patches 1 and 3), with Byzantine signers that sign
//      anything and an adversary that delivers any vote to any node in any order.
//
// Votes are never lost from `sent`; delivery is arbitrary, so the safety
// checks hold under full asynchrony. Liveness is not modelled here (the
// simulation suite covers it).
//
// Run: see crates/consensus/quint/README.md.
module weighted_simplex {
  // ---- parameters ---------------------------------------------------------
  const NODES: Set[str]
  const WEIGHT: str -> int
  const BYZ: Set[str]
  const MAX_VIEW: int
  const BLOCKS: Set[str]
  const ORDER: List[str]          // leader rotation, one seat per view (seats, not weight)

  type Proposal = { view: int, pview: int, pid: str, id: str }
  type Vote = { kind: str, view: int, prop: Proposal, signer: str }

  // ---- committee arithmetic (spec W1, W2) ---------------------------------
  pure def weightOf(S: Set[str], w: str -> int): int = S.fold(0, (acc, n) => acc + w.get(n))
  def wt(S: Set[str]): int = weightOf(S, WEIGHT)

  val TOTAL = wt(NODES)
  val Q = (2 * TOTAL) / 3 + 1
  val F = (NODES.size() - 1) / 3
  val HONEST = NODES.exclude(BYZ)
  val SUBSETS = NODES.powerset()

  // W1: n = 3f + 1 and the voting-power cap (any f seats weigh under W/3).
  val CommitteeShape = NODES.size() == 3 * F + 1
  val CapHolds = SUBSETS.forall(S => S.size() == F implies 3 * wt(S) < TOTAL)
  // The fault assumption: Byzantine weight under W/3.
  val ByzBound = 3 * wt(BYZ) < TOTAL

  // Lemma L1: two quorums share more than W/3 of weight, so more than any
  // Byzantine weight. Holds for every committee (no cap needed).
  val QuorumIntersection = SUBSETS.forall(S1 => SUBSETS.forall(S2 =>
    (wt(S1) >= Q and wt(S2) >= Q) implies 3 * wt(S1.intersect(S2)) > TOTAL))
  // Lemma L2: honest weight alone reaches Q.
  val HonestQuorum = ByzBound implies wt(HONEST) >= Q
  // Lemma L3 (needs W1): weight quorum iff at least 2f + 1 seats.
  val QuorumIffSeats = SUBSETS.forall(S => (wt(S) >= Q) iff (S.size() >= 2 * F + 1))
  // Lemma L4 (needs W1): any set under W/3 of weight has at most f seats.
  val LightSetsAreSmall = SUBSETS.forall(S => 3 * wt(S) < TOTAL implies S.size() <= F)
  // Lemma L5 (needs W1): every quorum holds f + 1 honest seats for every
  // admissible Byzantine set, which is minimum_shards in the coded marshal.
  val HonestShards = SUBSETS.forall(B => 3 * wt(B) < TOTAL implies
    SUBSETS.forall(S => wt(S) >= Q implies S.exclude(B).size() >= F + 1))

  val UnconditionalLemmas = QuorumIntersection and HonestQuorum
  val CapLemmas = (CommitteeShape and CapHolds) implies
    (QuorumIffSeats and LightSetsAreSmall and HonestShards)

  // ---- proposals and certificates -----------------------------------------
  pure def nullProp(v: int): Proposal = { view: v, pview: -1, pid: "", id: "" }

  val ALL_PROPS: Set[Proposal] = 1.to(MAX_VIEW).map(v =>
    0.to(MAX_VIEW).filter(pv => pv < v).map(pv =>
      (if (pv == 0) Set("g") else BLOCKS).map(x =>
        BLOCKS.map(y => { view: v, pview: pv, pid: x, id: y })
      ).flatten()
    ).flatten()
  ).flatten()

  def propsAt(v: int): Set[Proposal] = ALL_PROPS.filter(p => p.view == v)

  def signers(votes: Set[Vote], kind: str, v: int, p: Proposal): Set[str] =
    votes.filter(m => m.kind == kind and m.view == v and m.prop == p).map(m => m.signer)

  // A certificate is any set of votes for one subject whose distinct signers
  // weigh at least Q (Patch 2 verification, V4).
  def hasCert(votes: Set[Vote], kind: str, v: int, p: Proposal): bool =
    wt(signers(votes, kind, v, p)) >= Q

  def nullified(votes: Set[Vote], v: int): bool = hasCert(votes, "nullify", v, nullProp(v))

  def parentKnown(votes: Set[Vote], p: Proposal): bool =
    if (p.pview == 0) p.pid == "g"
    else propsAt(p.pview).exists(q => q.id == p.pid and hasCert(votes, "notarize", p.pview, q))

  // Simplex validity: a notarized parent and a nullification for every view
  // between the parent and the proposal.
  def validProposal(votes: Set[Vote], p: Proposal): bool =
    parentKnown(votes, p) and
      1.to(MAX_VIEW).forall(u => (p.pview < u and u < p.view) implies nullified(votes, u))

  // ---- state ----------------------------------------------------------------
  var sent: Set[Vote]               // every vote ever signed
  var recv: str -> Set[Vote]        // votes delivered to each honest node
  var cur: str -> int               // each honest node's view
  var didNotarize: str -> Set[int]
  var didNullify: str -> Set[int]
  var didFinalize: str -> Set[int]
  var proposed: int -> Set[Proposal] // proposals broadcast for each view

  def leaderOf(v: int): str = ORDER[v % ORDER.length()]

  action init = all {
    proposed' = 1.to(MAX_VIEW).mapBy(_ => Set()),
    sent' = Set(),
    recv' = HONEST.mapBy(_ => Set()),
    cur' = HONEST.mapBy(_ => 1),
    didNotarize' = HONEST.mapBy(_ => Set()),
    didNullify' = HONEST.mapBy(_ => Set()),
    didFinalize' = HONEST.mapBy(_ => Set()),
  }

  // An honest vote is journaled and seen by its signer at once, then sent;
  // any subset of the other honest nodes may receive it in the same step
  // (the rest may get it later through `deliver`, or never).
  action castHonest(n: str, m: Vote): bool = {
    nondet targets = HONEST.powerset().oneOf()
    all {
      sent' = sent.union(Set(m)),
      recv' = recv.keys().mapBy(k =>
        if (k == n or targets.contains(k)) recv.get(k).union(Set(m)) else recv.get(k)),
    }
  }

  action honestNotarize = {
    nondet n = HONEST.oneOf()
    val v = cur.get(n)
    nondet p = proposed.get(v).oneOf()
    all {
      not(didNotarize.get(n).contains(v)),
      not(didNullify.get(n).contains(v)),
      validProposal(recv.get(n), p),
      castHonest(n, { kind: "notarize", view: v, prop: p, signer: n }),
      didNotarize' = didNotarize.setBy(n, s => s.union(Set(v))),
      cur' = cur, didNullify' = didNullify, didFinalize' = didFinalize,
      proposed' = proposed,
    }
  }

  // A timeout may fire at any moment; nullify is excluded only after finalize.
  action honestNullify = {
    nondet n = HONEST.oneOf()
    val v = cur.get(n)
    all {
      not(didNullify.get(n).contains(v)),
      not(didFinalize.get(n).contains(v)),
      castHonest(n, { kind: "nullify", view: v, prop: nullProp(v), signer: n }),
      didNullify' = didNullify.setBy(n, s => s.union(Set(v))),
      cur' = cur, didNotarize' = didNotarize, didFinalize' = didFinalize,
      proposed' = proposed,
    }
  }

  // Finalize a locally notarized proposal of any entered view not nullified.
  action honestFinalize = {
    nondet n = HONEST.oneOf()
    nondet v = 1.to(MAX_VIEW).filter(u => u <= cur.get(n)).oneOf()
    nondet p = propsAt(v).filter(q => hasCert(recv.get(n), "notarize", v, q)).oneOf()
    all {
      not(didNullify.get(n).contains(v)),
      not(didFinalize.get(n).contains(v)),
      castHonest(n, { kind: "finalize", view: v, prop: p, signer: n }),
      didFinalize' = didFinalize.setBy(n, s => s.union(Set(v))),
      cur' = cur, didNotarize' = didNotarize, didNullify' = didNullify,
      proposed' = proposed,
    }
  }

  // Leave view v on a local notarization or nullification of v.
  action honestAdvance = {
    nondet n = HONEST.oneOf()
    val v = cur.get(n)
    all {
      v < MAX_VIEW,
      nullified(recv.get(n), v) or propsAt(v).exists(p => hasCert(recv.get(n), "notarize", v, p)),
      cur' = cur.set(n, v + 1),
      sent' = sent, recv' = recv,
      didNotarize' = didNotarize, didNullify' = didNullify, didFinalize' = didFinalize,
      proposed' = proposed,
    }
  }

  // An honest leader proposes once, in its current view, a proposal valid
  // under its own votes. A Byzantine leader proposes anything, any number of
  // times (no proposer signature: decision 0002; its notarize vote is what counts).
  action propose = {
    nondet v = 1.to(MAX_VIEW).oneOf()
    val l = leaderOf(v)
    nondet p = propsAt(v).filter(q => BYZ.contains(l) or validProposal(recv.get(l), q)).oneOf()
    all {
      if (BYZ.contains(l)) true
      else all { cur.get(l) == v, proposed.get(v) == Set(), validProposal(recv.get(l), p) },
      proposed' = proposed.setBy(v, s => s.union(Set(p))),
      sent' = sent, recv' = recv, cur' = cur,
      didNotarize' = didNotarize, didNullify' = didNullify, didFinalize' = didFinalize,
    }
  }

  // A Byzantine signer signs anything, any number of times.
  action byzSign = {
    nondet b = BYZ.oneOf()
    nondet kind = Set("notarize", "nullify", "finalize").oneOf()
    nondet v = 1.to(MAX_VIEW).oneOf()
    nondet p = propsAt(v).oneOf()
    all {
      sent' = sent.union(Set({ kind: kind, view: v, prop: if (kind == "nullify") nullProp(v) else p, signer: b })),
      recv' = recv, cur' = cur,
      didNotarize' = didNotarize, didNullify' = didNullify, didFinalize' = didFinalize,
      proposed' = proposed,
    }
  }

  // A Byzantine signer copies an honest vote (same kind, view and proposal).
  // A special case of `byzSign`, listed so random runs see Byzantine weight
  // complete quorums that honest votes alone would not.
  action byzFollow = {
    nondet b = BYZ.oneOf()
    nondet m = sent.filter(x => HONEST.contains(x.signer)).oneOf()
    all {
      sent' = sent.union(Set({ ...m, signer: b })),
      recv' = recv, cur' = cur,
      didNotarize' = didNotarize, didNullify' = didNullify, didFinalize' = didFinalize,
      proposed' = proposed,
    }
  }

  // The network delivers any signed vote to any honest node (no certificate
  // broadcast: Patch 3). Selective delivery of Byzantine votes is included.
  action deliver = {
    nondet m = sent.oneOf()
    nondet targets = HONEST.powerset().oneOf()
    all {
      recv' = recv.keys().mapBy(n => if (targets.contains(n)) recv.get(n).union(Set(m)) else recv.get(n)),
      sent' = sent, cur' = cur,
      didNotarize' = didNotarize, didNullify' = didNullify, didFinalize' = didFinalize,
      proposed' = proposed,
    }
  }

  // Catch-up: one honest node receives every vote signed so far.
  // The same states are reachable through repeated `deliver`; this only
  // shortens the path so random runs reach finalizations.
  action catchUp = {
    nondet n = HONEST.oneOf()
    all {
      recv' = recv.set(n, recv.get(n).union(sent)),
      sent' = sent, cur' = cur,
      didNotarize' = didNotarize, didNullify' = didNullify, didFinalize' = didFinalize,
      proposed' = proposed,
    }
  }

  // Honest actions are listed more than once, and byzFollow and catchUp are
  // included, only to steer the random simulator toward deep runs; none of
  // this changes the reachable states. Ranges are over constants (filtered)
  // so that Apalache (`quint verify`) accepts the model.
  action step = any {
    propose, honestNotarize, honestNullify, honestFinalize, honestAdvance,
    propose, honestNotarize, honestFinalize, honestAdvance,
    honestNotarize, honestFinalize, honestAdvance,
    all { BYZ.size() > 0, byzSign },
    all { BYZ.size() > 0, sent.exists(x => HONEST.contains(x.signer)), byzFollow },
    all { sent.size() > 0, deliver },
    all { sent.size() > 0, catchUp },
  }

  // ---- safety (spec M3), over everything ever signed -------------------------
  def notarizedG(v: int, p: Proposal): bool = hasCert(sent, "notarize", v, p)
  def finalizedG(v: int, p: Proposal): bool = hasCert(sent, "finalize", v, p)
  def nullifiedG(v: int): bool = nullified(sent, v)

  // S1: at most one proposal is notarized per view.
  val UniqueNotarization = 1.to(MAX_VIEW).forall(v =>
    propsAt(v).forall(p1 => propsAt(v).forall(p2 =>
      (notarizedG(v, p1) and notarizedG(v, p2)) implies p1 == p2)))

  // S2: a finalized view is never nullified.
  val NoFinalizeAndNullify = 1.to(MAX_VIEW).forall(v =>
    not(nullifiedG(v) and propsAt(v).exists(p => finalizedG(v, p))))

  // S3: a finalized proposal is notarized (finalize votes follow a notarization).
  val FinalizedIsNotarized = ALL_PROPS.forall(p => finalizedG(p.view, p) implies notarizedG(p.view, p))

  // S4: every later notarized proposal descends through the finalized view:
  // it neither skips it nor names another block there.
  val NoSkipOfFinalized = ALL_PROPS.forall(p =>
    finalizedG(p.view, p) implies ALL_PROPS.forall(p2 =>
      (p2.view > p.view and notarizedG(p2.view, p2)) implies
        (p2.pview > p.view or (p2.pview == p.view and p2.pid == p.id))))

  val Safety = UniqueNotarization and NoFinalizeAndNullify and FinalizedIsNotarized and NoSkipOfFinalized

  // Witnesses for non-vacuity (quint run --witnesses): runs that reach a
  // finalization, a finalization after a nullified view, honest notarize
  // votes split between two proposals of one view, and a Byzantine notarize
  // equivocation.
  val SomeFinalization = ALL_PROPS.exists(p => finalizedG(p.view, p))
  val FinalizationOverNullified = ALL_PROPS.exists(p =>
    p.pview + 1 < p.view and finalizedG(p.view, p))
  val HonestSplit = sent.exists(m1 => sent.exists(m2 =>
    m1.kind == "notarize" and m2.kind == "notarize" and m1.view == m2.view
    and m1.prop != m2.prop and HONEST.contains(m1.signer) and HONEST.contains(m2.signer)))
  val ByzEquivocated = sent.exists(m1 => sent.exists(m2 =>
    m1.signer == m2.signer and m1.kind == "notarize" and m2.kind == "notarize"
    and m1.view == m2.view and m1.prop != m2.prop))
}

// ---- instances ----------------------------------------------------------------

// n = 4, equal weights, one Byzantine seat.
module n4_equal {
  import weighted_simplex(
    NODES = Set("v1", "v2", "v3", "v4"),
    WEIGHT = Map("v1" -> 1, "v2" -> 1, "v3" -> 1, "v4" -> 1),
    BYZ = Set("v4"),
    MAX_VIEW = 3,
    BLOCKS = Set("a", "b"),
    ORDER = ["v1", "v2", "v3", "v4"]
  ).*
}

// n = 4, skewed weights under the cap; the heaviest seat is Byzantine and
// leads view 2.
module n4_skewed {
  import weighted_simplex(
    NODES = Set("v1", "v2", "v3", "v4"),
    WEIGHT = Map("v1" -> 3, "v2" -> 3, "v3" -> 3, "v4" -> 2),
    BYZ = Set("v1"),
    MAX_VIEW = 3,
    BLOCKS = Set("a", "b"),
    ORDER = ["v4", "v2", "v1", "v3"]
  ).*
}

// n = 7, skewed weights under the cap; the two heaviest seats are Byzantine
// and v2 leads view 2, between honest views 1 and 3.
module n7_skewed {
  import weighted_simplex(
    NODES = Set("v1", "v2", "v3", "v4", "v5", "v6", "v7"),
    WEIGHT = Map("v1" -> 4, "v2" -> 4, "v3" -> 4, "v4" -> 4, "v5" -> 3, "v6" -> 3, "v7" -> 3),
    BYZ = Set("v1", "v2"),
    MAX_VIEW = 3,
    BLOCKS = Set("a", "b"),
    ORDER = ["v1", "v3", "v2", "v4", "v5", "v6", "v7"]
  ).*
}

// n = 5, cap violated: weighted safety must still hold (it rests on weights,
// not on the cap), while the cap lemmas do not apply.
module n5_uncapped {
  import weighted_simplex(
    NODES = Set("v1", "v2", "v3", "v4", "v5"),
    WEIGHT = Map("v1" -> 5, "v2" -> 1, "v3" -> 1, "v4" -> 1, "v5" -> 1),
    BYZ = Set("v2", "v3"),
    MAX_VIEW = 3,
    BLOCKS = Set("a", "b"),
    ORDER = ["v1", "v2", "v3", "v4", "v5"]
  ).*
}

// Negative control: Byzantine weight at W/2 breaks the assumption, so the
// simulator must find a safety violation.
module n4_too_byzantine {
  import weighted_simplex(
    NODES = Set("v1", "v2", "v3", "v4"),
    WEIGHT = Map("v1" -> 1, "v2" -> 1, "v3" -> 1, "v4" -> 1),
    BYZ = Set("v3", "v4"),
    MAX_VIEW = 3,
    BLOCKS = Set("a", "b"),
    ORDER = ["v1", "v2", "v3", "v4"]
  ).*
}
