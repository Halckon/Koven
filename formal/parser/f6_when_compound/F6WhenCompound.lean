/-!
  F6 Slice 27 (`SPEC-0529`): `when_boundary/compound.rs` machine-checked model proofs.

  Covers:
  1. `CompoundScan` stack/rejection conservation, `(first, 0)` bottom preservation,
     `leaveThen` depth popping postcondition, `reachArrow` exactness, and `collect`
     monotonicity (4 unbounded theorems over arbitrary `List CompoundEvent` / `Nat`).
  2. `isSeparatedGroupOpener`, `groupedSelectorFollowerAction`,
     `groupSelectorOpenerAlwaysValid`, `groupSelectorIndexStep`, and
     `groupSelectorTokenAction` (1 unbounded + 2 complete finite domain; total 6 theorems).

  Evidence classification:
  - 4 theorems: `proved (model, unbounded)`
  - 2 theorems: `proved (model, complete finite domain)`
  - Does NOT claim full-input production G4.
-/

namespace F6WhenCompound

inductive CompoundEvent where
  | addCandidate (raw : Nat) (elseDepth : Nat)
  | leaveThen (elseDepth : Nat)
  | leaveBodyExpr
  | reachArrow (elseDepth : Nat)
  deriving DecidableEq, Repr

structure CompoundScan where
  first : Nat
  pending : List (Nat × Nat)   -- stored top-first (head is stack top, last is bottom)
  rejected : List Nat
  boundary : Option Nat
  collect : Bool
  deriving DecidableEq, Repr

def CompoundScan.init (first : Nat) : CompoundScan :=
  { first := first
    pending := [(first, 0)]
    rejected := []
    boundary := none
    collect := true }

def shouldPopOnLeaveThen (elseDepth candidateDepth : Nat) : Bool :=
  elseDepth > 0 && candidateDepth >= elseDepth

def popLeaveThen (elseDepth : Nat) :
    List (Nat × Nat) → List Nat → List (Nat × Nat) × List Nat
  | [], rej => ([], rej)
  | (raw, depth) :: rest, rej =>
      if shouldPopOnLeaveThen elseDepth depth then
        popLeaveThen elseDepth rest (raw :: rej)
      else
        ((raw, depth) :: rest, rej)

def arrowBoundary (top : Option (Nat × Nat)) (elseDepth : Nat) : Option Nat :=
  match top with
  | some (raw, depth) => if depth == elseDepth then some raw else none
  | none => none

def publishEntry (boundary : Option Nat) (raw : Nat) : Bool :=
  match boundary with
  | some b => b == raw
  | none => false

def stepCompoundScan (s : CompoundScan) (ev : CompoundEvent) : CompoundScan :=
  match ev with
  | .addCandidate raw depth =>
      { s with pending := (raw, depth) :: s.pending }
  | .leaveThen elseDepth =>
      if elseDepth == 0 then s
      else
        let (p', r') := popLeaveThen elseDepth s.pending s.rejected
        { s with pending := p', rejected := r' }
  | .leaveBodyExpr =>
      { s with collect := false }
  | .reachArrow elseDepth =>
      { s with boundary := arrowBoundary s.pending.head? elseDepth }

def runCompoundScan (s : CompoundScan) (evs : List CompoundEvent) : CompoundScan :=
  evs.foldl stepCompoundScan s

def countAddCandidate : List CompoundEvent → Nat
  | [] => 0
  | .addCandidate _ _ :: rest => 1 + countAddCandidate rest
  | _ :: rest => countAddCandidate rest

def hasBottomFirst (first : Nat) (p : List (Nat × Nat)) : Prop :=
  ∃ prefix_, p = prefix_ ++ [(first, 0)]

private theorem popLeaveThen_zero (p : List (Nat × Nat)) (r : List Nat) :
    popLeaveThen 0 p r = (p, r) := by
  cases p with
  | nil => rfl
  | cons hd tl =>
      rcases hd with ⟨raw, depth⟩
      simp [popLeaveThen, shouldPopOnLeaveThen]

private theorem popLeaveThen_conservation (elseDepth : Nat) :
    ∀ (p : List (Nat × Nat)) (r : List Nat),
      let res := popLeaveThen elseDepth p r
      res.1.length + res.2.length = p.length + r.length := by
  intro p
  induction p with
  | nil =>
      intro r
      simp [popLeaveThen]
  | cons hd tl ih =>
      intro r
      rcases hd with ⟨raw, depth⟩
      simp only [popLeaveThen]
      split
      · have h := ih (raw :: r)
        simp only [List.length_cons] at h ⊢
        omega
      · simp

private theorem popLeaveThen_preserves_bottom (first elseDepth : Nat) :
    ∀ (prefix_ : List (Nat × Nat)) (r : List Nat),
      hasBottomFirst first (popLeaveThen elseDepth (prefix_ ++ [(first, 0)]) r).1 := by
  intro prefix_
  induction prefix_ with
  | nil =>
      intro r
      cases elseDepth <;> simp [popLeaveThen, shouldPopOnLeaveThen, hasBottomFirst]
  | cons hd tl ih =>
      intro r
      rcases hd with ⟨raw, depth⟩
      simp only [List.cons_append, popLeaveThen]
      by_cases hcond : shouldPopOnLeaveThen elseDepth depth = true
      · simp only [hcond, ↓reduceIte]
        exact ih (raw :: r)
      · simp only [hcond, ↓reduceIte]
        exact ⟨(raw, depth) :: tl, rfl⟩

private theorem popLeaveThen_head_lt (elseDepth : Nat) (hpos : elseDepth > 0) :
    ∀ (p : List (Nat × Nat)) (r : List Nat),
      match (popLeaveThen elseDepth p r).1 with
      | [] => True
      | (_, depth) :: _ => depth < elseDepth := by
  intro p
  induction p with
  | nil =>
      intro r
      simp [popLeaveThen]
  | cons hd tl ih =>
      intro r
      rcases hd with ⟨raw, depth⟩
      simp only [popLeaveThen]
      by_cases hcond : shouldPopOnLeaveThen elseDepth depth = true
      · simp only [hcond, ↓reduceIte]
        exact ih (raw :: r)
      · simp only [hcond, ↓reduceIte]
        simp only [shouldPopOnLeaveThen, Bool.and_eq_true, decide_eq_true_eq, not_and] at hcond
        have hlt := hcond hpos
        dsimp
        omega

/-- Theorem 1 (unbounded): `CompoundScan` preserves `(first, 0)` at stack bottom and conserves
    total candidate count across any finite sequence of events. -/
theorem compoundScan_preserves_first_and_conservation
    (first : Nat) (evs : List CompoundEvent) :
    let final := runCompoundScan (CompoundScan.init first) evs
    hasBottomFirst first final.pending ∧
      final.pending.length + final.rejected.length = 1 + countAddCandidate evs := by
  suffices h :
      ∀ (s : CompoundScan) (evs : List CompoundEvent),
        hasBottomFirst first s.pending →
        let final := runCompoundScan s evs
        hasBottomFirst first final.pending ∧
          final.pending.length + final.rejected.length =
            s.pending.length + s.rejected.length + countAddCandidate evs by
    have h0 := h (CompoundScan.init first) evs ⟨[], rfl⟩
    simpa [CompoundScan.init, Nat.add_comm, Nat.add_left_comm, Nat.add_assoc] using h0
  intro s evs
  induction evs generalizing s with
  | nil =>
      intro hb
      exact ⟨hb, by simp [runCompoundScan, countAddCandidate]⟩
  | cons ev rest ih =>
      intro hb
      cases ev with
      | addCandidate raw depth =>
          rcases hb with ⟨prefix_, hp⟩
          have hb' : hasBottomFirst first (stepCompoundScan s (.addCandidate raw depth)).pending :=
            ⟨(raw, depth) :: prefix_, by simp [stepCompoundScan, hp]⟩
          have hrest := ih (stepCompoundScan s (.addCandidate raw depth)) hb'
          refine ⟨hrest.1, ?_⟩
          have hlen := hrest.2
          simp only [runCompoundScan, List.foldl_cons, stepCompoundScan, List.length_cons,
            countAddCandidate] at hlen ⊢
          omega
      | leaveThen elseDepth =>
          rcases hb with ⟨prefix_, hp⟩
          have hb' : hasBottomFirst first (stepCompoundScan s (.leaveThen elseDepth)).pending := by
            simp only [stepCompoundScan]
            split
            · exact ⟨prefix_, hp⟩
            · rw [hp]
              exact popLeaveThen_preserves_bottom first elseDepth prefix_ s.rejected
          have hrest := ih (stepCompoundScan s (.leaveThen elseDepth)) hb'
          refine ⟨hrest.1, ?_⟩
          have hlen := hrest.2
          have hcons :
              (stepCompoundScan s (.leaveThen elseDepth)).pending.length +
                (stepCompoundScan s (.leaveThen elseDepth)).rejected.length =
                s.pending.length + s.rejected.length := by
            simp only [stepCompoundScan]
            split
            · rfl
            · exact popLeaveThen_conservation elseDepth s.pending s.rejected
          simp only [runCompoundScan, List.foldl_cons, countAddCandidate] at hlen ⊢
          omega
      | leaveBodyExpr =>
          have hb' : hasBottomFirst first (stepCompoundScan s .leaveBodyExpr).pending := hb
          have hrest := ih (stepCompoundScan s .leaveBodyExpr) hb'
          simpa [runCompoundScan, List.foldl_cons, stepCompoundScan, countAddCandidate] using hrest
      | reachArrow elseDepth =>
          have hb' : hasBottomFirst first (stepCompoundScan s (.reachArrow elseDepth)).pending := hb
          have hrest := ih (stepCompoundScan s (.reachArrow elseDepth)) hb'
          simpa [runCompoundScan, List.foldl_cons, stepCompoundScan, countAddCandidate] using hrest

/-- Theorem 2 (unbounded): `leaveThen 0` is a no-op, and `leaveThen d` for `d > 0` pops every
    trailing candidate with `depth >= d` so the surviving top has `depth < d`. -/
theorem compoundScan_leaveThen_removes_ge_and_zero_noop
    (s : CompoundScan) (elseDepth : Nat) :
    (elseDepth = 0 → stepCompoundScan s (.leaveThen elseDepth) = s) ∧
    (elseDepth > 0 →
      match (stepCompoundScan s (.leaveThen elseDepth)).pending with
      | [] => True
      | (_, depth) :: _ => depth < elseDepth) := by
  constructor
  · intro hzero
    subst hzero
    simp [stepCompoundScan]
  · intro hpos
    have hne : (elseDepth == 0) = false := by
      simp only [beq_eq_false_iff_ne]
      omega
    simp only [stepCompoundScan, hne, Bool.false_eq_true, ↓reduceIte]
    exact popLeaveThen_head_lt elseDepth hpos s.pending s.rejected

/-- Theorem 3 (unbounded): `reachArrow` selects the stack top iff its depth matches `elseDepth`,
    and `collect = false` is a monotone sink across arbitrary future event traces. -/
theorem compoundScan_reachArrow_and_collect_monotone
    (s : CompoundScan) (elseDepth : Nat) (evs : List CompoundEvent) :
    ((stepCompoundScan s (.reachArrow elseDepth)).boundary = arrowBoundary s.pending.head? elseDepth) ∧
    (s.collect = false → (runCompoundScan s evs).collect = false) := by
  constructor
  · rfl
  · induction evs generalizing s with
    | nil =>
        intro hc
        exact hc
    | cons ev rest ih =>
        intro hc
        have hc' : (stepCompoundScan s ev).collect = false := by
          cases ev with
          | addCandidate _ _ => simp [stepCompoundScan, hc]
          | leaveThen d =>
              simp only [stepCompoundScan]
              split <;> simp [hc]
          | leaveBodyExpr => simp [stepCompoundScan]
          | reachArrow _ => simp [stepCompoundScan, hc]
        exact ih (stepCompoundScan s ev) hc'

/-- Theorem 4 (unbounded): `groupSelectorIndexStep` returns `some nonempty` at `index = closer`,
    `some false` past `closer`, and `none` strictly before `closer`. -/
def groupSelectorIndexStep (index closer : Nat) (nonempty : Bool) : Option Bool :=
  if index == closer then some nonempty
  else if index > closer then some false
  else none

theorem groupSelectorIndexStep_spec (index closer : Nat) (nonempty : Bool) :
    (index = closer → groupSelectorIndexStep index closer nonempty = some nonempty) ∧
    (index > closer → groupSelectorIndexStep index closer nonempty = some false) ∧
    (index < closer → groupSelectorIndexStep index closer nonempty = none) := by
  refine ⟨?_, ?_, ?_⟩
  · intro heq
    subst heq
    simp [groupSelectorIndexStep]
  · intro hgt
    have hne : (index == closer) = false := by
      simp only [beq_eq_false_iff_ne]
      omega
    simp [groupSelectorIndexStep, hne, hgt]
  · intro hlt
    have hne : (index == closer) = false := by
      simp only [beq_eq_false_iff_ne]
      omega
    have hngt : ¬ index > closer := by omega
    simp [groupSelectorIndexStep, hne, hngt]

inductive CompoundLexemeKind where
  | leftParen
  | leftBracket
  | leftBrace
  | comma
  | semicolon
  | arrow
  | ampersand
  | less
  | kwSuper
  | stringStart
  | other
  deriving DecidableEq, Repr

inductive GroupedSelectorFollowerAction where
  | checkSameLine
  | continue_
  | checkPostfixOrInfix
  deriving DecidableEq, Repr

inductive GroupSelectorTokenAction where
  | reject
  | skipGroup
  | skipSuperMember
  | checkTypedCall
  | skipString
  | checkCastOrTypeTest
  deriving DecidableEq, Repr

def isSeparatedGroupOpener : CompoundLexemeKind → Bool
  | .leftParen | .leftBrace => true
  | _ => false

def groupedSelectorFollowerAction : CompoundLexemeKind → GroupedSelectorFollowerAction
  | .leftBrace => .checkSameLine
  | .comma => .continue_
  | _ => .checkPostfixOrInfix

def groupSelectorOpenerAlwaysValid : CompoundLexemeKind → Bool
  | .leftBrace => true
  | _ => false

def groupSelectorTokenAction : CompoundLexemeKind → GroupSelectorTokenAction
  | .comma | .semicolon | .arrow | .ampersand => .reject
  | .leftParen | .leftBracket | .leftBrace => .skipGroup
  | .kwSuper => .skipSuperMember
  | .less => .checkTypedCall
  | .stringStart => .skipString
  | .other => .checkCastOrTypeTest

/-- Theorem 5 (complete finite domain): exact characterization of separated group openers,
    follower continuation actions, and always-valid `{` openers. -/
theorem separatedGroupOpener_and_followerAction_spec (k : CompoundLexemeKind) :
    (isSeparatedGroupOpener k = true ↔ (k = .leftParen ∨ k = .leftBrace)) ∧
    (groupedSelectorFollowerAction k = .checkSameLine ↔ k = .leftBrace) ∧
    (groupedSelectorFollowerAction k = .continue_ ↔ k = .comma) ∧
    (groupSelectorOpenerAlwaysValid k = true ↔ k = .leftBrace) := by
  cases k <;> decide

/-- Theorem 6 (complete finite domain): exact 6-way partition of `groupSelectorTokenAction`
    and consistency with `isSeparatedGroupOpener`. -/
theorem groupSelectorTokenAction_spec (k : CompoundLexemeKind) :
    (groupSelectorTokenAction k = .reject ↔
      (k = .comma ∨ k = .semicolon ∨ k = .arrow ∨ k = .ampersand)) ∧
    (groupSelectorTokenAction k = .skipGroup ↔
      (k = .leftParen ∨ k = .leftBracket ∨ k = .leftBrace)) ∧
    (groupSelectorTokenAction k = .skipSuperMember ↔ k = .kwSuper) ∧
    (groupSelectorTokenAction k = .checkTypedCall ↔ k = .less) ∧
    (groupSelectorTokenAction k = .skipString ↔ k = .stringStart) ∧
    (isSeparatedGroupOpener k = true → groupSelectorTokenAction k = .skipGroup) := by
  cases k <;> decide

end F6WhenCompound
