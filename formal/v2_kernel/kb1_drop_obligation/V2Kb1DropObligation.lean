/-
  V2 Kernel Design-Time Proof — KB1: Single-Track Drop Obligation & Raw-Pointer Barrier
  ====================================================================================
  Models the core KB1 calculus from:
    - docs/proposals/v2-kernel-formal-verification-plan.md (§2, KB1)
    - docs/proposals/drop-obligation-model.md (single-track DropPolicy, V1–V5, open)
    - docs/proposals/evolution-01-kernel-and-decisions.md (D10 place-level raw-pointer barrier)

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb1DropObligation

/-- Static ownership availability state along control-flow paths (T1 / K10). -/
inductive Avail where
  | owned
  | moved
  | maybeMoved
  deriving DecidableEq, Repr

/-- Information-order join at CFG merge points (branch/loop join). -/
def joinAvail : Avail → Avail → Avail
  | .owned, .owned => .owned
  | .moved, .moved => .moved
  | _, _ => .maybeMoved

/-- Information order `a ⊑ b`: `owned ⊑ maybeMoved`, `moved ⊑ maybeMoved`, reflexive. -/
def leAvail : Avail → Avail → Prop
  | .owned, .owned => True
  | .moved, .moved => True
  | _, .maybeMoved => True
  | _, _ => False

/-- Single-track drop policy with place-level D10 raw-pointer barrier. -/
structure OwnerMeta where
  observable : Bool     -- deinit or contains observable field (¬EarlyDrop)
  hasActiveLoan : Bool  -- K3/K18: live loan pointing to this owner
  addressTaken : Bool   -- D10: raw pointer taken to this place (lexical barrier)
  deriving DecidableEq, Repr

/-- Early-drop permission: permitted iff non-observable, no live loan, no D10 barrier, and owned. -/
def canEarlyDrop (m : OwnerMeta) (s : Avail) : Bool :=
  !m.observable && !m.hasActiveLoan && !m.addressTaken && (s == .owned)

/-- Concrete runtime cleanup action emitted at scope exit or failure exit. -/
inductive CleanupAction where
  | noDrop
  | unconditionalDrop
  | conditionalDrop
  deriving DecidableEq, Repr

/-- Single-track cleanup plan for an owner at any normal or failure exit. -/
def exitCleanup : Avail → CleanupAction
  | .owned => .unconditionalDrop
  | .moved => .noDrop
  | .maybeMoved => .conditionalDrop

/-- Runtime concrete ownership state of a single owner along a concrete execution path. -/
inductive ConcreteState where
  | liveOwned
  | movedOut
  | dropped
  deriving DecidableEq, Repr

/-- Compatibility between concrete runtime state and static abstract state `Avail`. -/
def compatible : ConcreteState → Avail → Prop
  | .liveOwned, .owned => True
  | .liveOwned, .maybeMoved => True
  | .movedOut, .moved => True
  | .movedOut, .maybeMoved => True
  | _, _ => False

/-- Execute a planned exit cleanup on a concrete runtime state, returning `(newState, dropCount)`. -/
def runExitCleanup (act : CleanupAction) (c : ConcreteState) : ConcreteState × Nat :=
  match act, c with
  | .noDrop, s => (s, 0)
  | .unconditionalDrop, .liveOwned => (.dropped, 1)
  | .unconditionalDrop, s => (s, 1) -- would be a bug (double drop / drop moved)
  | .conditionalDrop, .liveOwned => (.dropped, 1)
  | .conditionalDrop, s => (s, 0)

/-- An `open this as f_1, ..., f_k` operation atomically disarms the outer `deinit`
    obligation (moving outer to `.movedOut` with 0 outer `deinit` runs) and yields
    `k` fresh `.liveOwned` field obligations. -/
structure OpenState where
  outer : ConcreteState
  outerDeinitRuns : Nat
  liveFields : Nat
  deriving DecidableEq, Repr

def applyOpen (fieldCount : Nat) (st : OpenState) : Option OpenState :=
  match st.outer with
  | .liveOwned => some { outer := .movedOut, outerDeinitRuns := st.outerDeinitRuns, liveFields := fieldCount }
  | _ => none

-- ============================================================================
-- Theorem 1–4: Three-valued Avail join forms a bounded join-semilattice
-- ============================================================================

theorem joinAvail_comm (a b : Avail) : joinAvail a b = joinAvail b a := by
  cases a <;> cases b <;> rfl

theorem joinAvail_assoc (a b c : Avail) :
    joinAvail (joinAvail a b) c = joinAvail a (joinAvail b c) := by
  cases a <;> cases b <;> cases c <;> rfl

theorem joinAvail_idem (a : Avail) : joinAvail a a = a := by
  cases a <;> rfl

theorem joinAvail_upper_bounds (a b : Avail) :
    leAvail a (joinAvail a b) ∧ leAvail b (joinAvail a b) := by
  cases a <;> cases b <;> exact ⟨trivial, trivial⟩

-- ============================================================================
-- Theorem 5–6: D10 raw-pointer barrier & live-loan barrier on early drop
-- ============================================================================

theorem canEarlyDrop_iff (m : OwnerMeta) (s : Avail) :
    canEarlyDrop m s = true ↔
      m.observable = false ∧ m.hasActiveLoan = false ∧ m.addressTaken = false ∧ s = .owned := by
  cases m with
  | mk obs loan addr =>
    cases obs <;> cases loan <;> cases addr <;> cases s <;> decide

theorem barriers_prevent_early_drop (m : OwnerMeta) (s : Avail)
    (h : m.observable = true ∨ m.hasActiveLoan = true ∨ m.addressTaken = true) :
    canEarlyDrop m s = false := by
  cases m with
  | mk obs loan addr =>
    cases obs <;> cases loan <;> cases addr <;> cases s <;> simp_all [canEarlyDrop]

-- ============================================================================
-- Theorem 7–8: Single-track exit cleanup soundness (exactly-once & zero double drop)
-- ============================================================================

/-- If concrete state `c` is compatible with static state `a`, then `exitCleanup a`
    leaves zero live obligations (`s' ≠ .liveOwned`), drops live owners exactly once,
    and drops moved-out owners zero times (no double drop, no leak). -/
theorem exitCleanup_sound (c : ConcreteState) (a : Avail) (h : compatible c a) :
    let (c', drops) := runExitCleanup (exitCleanup a) c
    c' ≠ .liveOwned ∧
      (c = .liveOwned → c' = .dropped ∧ drops = 1) ∧
      (c = .movedOut → c' = .movedOut ∧ drops = 0) := by
  cases c <;> cases a <;> simp [compatible] at h <;> simp [exitCleanup, runExitCleanup]

/-- Join preserves concrete compatibility from either incoming CFG branch. -/
theorem compatible_join_left (c : ConcreteState) (a b : Avail) (h : compatible c a) :
    compatible c (joinAvail a b) := by
  cases c <;> cases a <;> cases b <;> simp [compatible, joinAvail] at h ⊢

theorem compatible_join_right (c : ConcreteState) (a b : Avail) (h : compatible c b) :
    compatible c (joinAvail a b) := by
  rw [joinAvail_comm]
  exact compatible_join_left c b a h

-- ============================================================================
-- Theorem 9: `open` (consume and disarm deinit) never double-drops outer or leaks fields
-- ============================================================================

/-- Executing `open` on a live owner with `k` fields disarms outer `deinit` (0 runs),
    moves outer to `.movedOut` so subsequent exit cleanup performs 0 outer drops,
    and hands off exactly `k` live field obligations. -/
theorem open_disarms_outer_and_transfers_fields (k : Nat) :
    let init : OpenState := { outer := .liveOwned, outerDeinitRuns := 0, liveFields := 0 }
    match applyOpen k init with
    | some after =>
        after.outer = .movedOut ∧
        after.outerDeinitRuns = 0 ∧
        after.liveFields = k ∧
        runExitCleanup (exitCleanup .moved) after.outer = (.movedOut, 0)
    | none => False := by
  simp [applyOpen, exitCleanup, runExitCleanup]

-- ============================================================================
-- Theorem 10: Partial-order, LUB, compatibility monotonicity & open guard
-- ============================================================================

theorem leAvail_refl (a : Avail) : leAvail a a := by
  cases a <;> trivial

theorem leAvail_antisymm (a b : Avail) (hab : leAvail a b) (hba : leAvail b a) : a = b := by
  cases a <;> cases b <;> simp [leAvail] at hab hba ⊢

theorem leAvail_trans (a b c : Avail) (hab : leAvail a b) (hbc : leAvail b c) : leAvail a c := by
  cases a <;> cases b <;> cases c <;> simp [leAvail] at hab hbc ⊢

theorem joinAvail_lub (a b c : Avail) (hac : leAvail a c) (hbc : leAvail b c) :
    leAvail (joinAvail a b) c := by
  cases a <;> cases b <;> cases c <;> simp [leAvail, joinAvail] at hac hbc ⊢

theorem compatible_mono (c : ConcreteState) (a b : Avail)
    (hcomp : compatible c a) (hle : leAvail a b) : compatible c b := by
  cases c <;> cases a <;> cases b <;> simp [compatible, leAvail] at hcomp hle ⊢

theorem applyOpen_rejects_non_live (k : Nat) (st : OpenState) (h : st.outer ≠ .liveOwned) :
    applyOpen k st = none := by
  cases st with
  | mk outer runs fields =>
    cases outer <;> simp [applyOpen] at h ⊢

-- ============================================================================
-- Theorem 11–16: `cleanup::uniform::Slot` merge algebra & lattice height bound
-- ============================================================================

/-- Return-block cleanup slot identity (`cleanup::uniform::Slot`). -/
inductive UniformSlot where
  | known (res : Nat × Nat)
  | maybeOwned (res : Nat × Nat)
  | multiple
  deriving DecidableEq, Repr

/-- Merge a predecessor slot (`none` = empty on all paths of that predecessor). -/
def mergeUniformSlot : UniformSlot → Option UniformSlot → UniformSlot
  | s, some t =>
      if s == t then s
      else
        match s, t with
        | .known a, .maybeOwned b => if a == b then .maybeOwned a else .multiple
        | .maybeOwned a, .known b => if a == b then .maybeOwned a else .multiple
        | _, _ => .multiple
  | .known r, none => .maybeOwned r
  | .maybeOwned r, none => .maybeOwned r
  | .multiple, none => .multiple

/-- Lattice rank of `UniformSlot` (`0 < 1 < 2`), bounding fixpoint height by 2. -/
def uniformSlotRank : UniformSlot → Nat
  | .known _ => 0
  | .maybeOwned _ => 1
  | .multiple => 2

theorem uniformSlot_merge_idem (s : UniformSlot) :
    mergeUniformSlot s (some s) = s := by
  cases s <;> simp [mergeUniformSlot]

theorem uniformSlot_merge_multiple_absorbing (o : Option UniformSlot) :
    mergeUniformSlot .multiple o = .multiple := by
  cases o with
  | none => rfl
  | some t => cases t <;> simp [mergeUniformSlot]

theorem uniformSlot_merge_comm (a b : UniformSlot) :
    mergeUniformSlot a (some b) = mergeUniformSlot b (some a) := by
  cases a with
  | known r1 =>
    cases b with
    | known r2 =>
      by_cases h : r1 = r2
      · subst h; simp [mergeUniformSlot]
      · have hne : r2 ≠ r1 := Ne.symm h
        simp [mergeUniformSlot, h, hne]
    | maybeOwned r2 =>
      by_cases h : r1 = r2
      · subst h; simp [mergeUniformSlot]
      · have hne : r2 ≠ r1 := Ne.symm h
        simp [mergeUniformSlot, h, hne]
    | multiple => simp [mergeUniformSlot]
  | maybeOwned r1 =>
    cases b with
    | known r2 =>
      by_cases h : r1 = r2
      · subst h; simp [mergeUniformSlot]
      · have hne : r2 ≠ r1 := Ne.symm h
        simp [mergeUniformSlot, h, hne]
    | maybeOwned r2 =>
      by_cases h : r1 = r2
      · subst h; simp [mergeUniformSlot]
      · have hne : r2 ≠ r1 := Ne.symm h
        simp [mergeUniformSlot, h, hne]
    | multiple => simp [mergeUniformSlot]
  | multiple =>
    cases b <;> simp [mergeUniformSlot]

theorem uniformSlot_merge_assoc (a b c : UniformSlot) :
    mergeUniformSlot (mergeUniformSlot a (some b)) (some c) =
      mergeUniformSlot a (some (mergeUniformSlot b (some c))) := by
  cases a with
  | known r1 =>
    cases b with
    | known r2 =>
      cases c with
      | known r3 =>
        by_cases h12 : r1 = r2 <;> by_cases h23 : r2 = r3 <;> simp_all [mergeUniformSlot]
      | maybeOwned r3 =>
        by_cases h12 : r1 = r2 <;> by_cases h23 : r2 = r3 <;> simp_all [mergeUniformSlot]
      | multiple =>
        by_cases h12 : r1 = r2 <;> simp_all [mergeUniformSlot]
    | maybeOwned r2 =>
      cases c with
      | known r3 =>
        by_cases h12 : r1 = r2 <;> by_cases h23 : r2 = r3 <;> simp_all [mergeUniformSlot]
      | maybeOwned r3 =>
        by_cases h12 : r1 = r2 <;> by_cases h23 : r2 = r3 <;> simp_all [mergeUniformSlot]
      | multiple =>
        by_cases h12 : r1 = r2 <;> simp_all [mergeUniformSlot]
    | multiple =>
      cases c <;> simp [mergeUniformSlot]
  | maybeOwned r1 =>
    cases b with
    | known r2 =>
      cases c with
      | known r3 =>
        by_cases h12 : r1 = r2 <;> by_cases h23 : r2 = r3 <;> simp_all [mergeUniformSlot]
      | maybeOwned r3 =>
        by_cases h12 : r1 = r2 <;> by_cases h23 : r2 = r3 <;> simp_all [mergeUniformSlot]
      | multiple =>
        by_cases h12 : r1 = r2 <;> simp_all [mergeUniformSlot]
    | maybeOwned r2 =>
      cases c with
      | known r3 =>
        by_cases h12 : r1 = r2 <;> by_cases h23 : r2 = r3 <;> simp_all [mergeUniformSlot]
      | maybeOwned r3 =>
        by_cases h12 : r1 = r2 <;> by_cases h23 : r2 = r3 <;> simp_all [mergeUniformSlot]
      | multiple =>
        by_cases h12 : r1 = r2 <;> simp_all [mergeUniformSlot]
    | multiple =>
      cases c <;> simp [mergeUniformSlot]
  | multiple =>
    cases b <;> cases c <;> simp [mergeUniformSlot]

theorem uniformSlot_merge_none_comm (a b : UniformSlot) :
    mergeUniformSlot (mergeUniformSlot a none) (some b) =
      mergeUniformSlot (mergeUniformSlot a (some b)) none := by
  cases a with
  | known r1 =>
    cases b with
    | known r2 =>
      by_cases h : r1 = r2 <;> simp_all [mergeUniformSlot]
    | maybeOwned r2 =>
      by_cases h : r1 = r2 <;> simp_all [mergeUniformSlot]
    | multiple => simp [mergeUniformSlot]
  | maybeOwned r1 =>
    cases b with
    | known r2 =>
      by_cases h : r1 = r2 <;> simp_all [mergeUniformSlot]
    | maybeOwned r2 =>
      by_cases h : r1 = r2 <;> simp_all [mergeUniformSlot]
    | multiple => simp [mergeUniformSlot]
  | multiple =>
    cases b <;> simp [mergeUniformSlot]

theorem uniformSlot_rank_strict_on_change (s : UniformSlot) (o : Option UniformSlot)
    (hne : mergeUniformSlot s o ≠ s) :
    uniformSlotRank s < uniformSlotRank (mergeUniformSlot s o) := by
  cases o with
  | none =>
    cases s with
    | known r => simp [mergeUniformSlot, uniformSlotRank]
    | maybeOwned r => simp [mergeUniformSlot] at hne
    | multiple => simp [mergeUniformSlot] at hne
  | some t =>
    cases s with
    | known r1 =>
      cases t with
      | known r2 =>
        by_cases h : r1 = r2 <;> simp_all [mergeUniformSlot, uniformSlotRank]
      | maybeOwned r2 =>
        by_cases h : r1 = r2 <;> simp_all [mergeUniformSlot, uniformSlotRank]
      | multiple => simp [mergeUniformSlot, uniformSlotRank]
    | maybeOwned r1 =>
      cases t with
      | known r2 =>
        by_cases h : r1 = r2 <;> simp_all [mergeUniformSlot, uniformSlotRank]
      | maybeOwned r2 =>
        by_cases h : r1 = r2 <;> simp_all [mergeUniformSlot, uniformSlotRank]
      | multiple => simp [mergeUniformSlot, uniformSlotRank]
    | multiple =>
      cases t <;> simp [mergeUniformSlot] at hne

-- ============================================================================
-- Theorem 17–22: Cleanup-action bijections & UniformSlot rank monotonicity
-- ============================================================================

theorem exitCleanup_noDrop_iff_moved (a : Avail) :
    exitCleanup a = .noDrop ↔ a = .moved := by
  cases a <;> simp [exitCleanup]

theorem exitCleanup_unconditional_iff_owned (a : Avail) :
    exitCleanup a = .unconditionalDrop ↔ a = .owned := by
  cases a <;> simp [exitCleanup]

theorem exitCleanup_conditional_iff_maybeMoved (a : Avail) :
    exitCleanup a = .conditionalDrop ↔ a = .maybeMoved := by
  cases a <;> simp [exitCleanup]

theorem runExitCleanup_conditional_never_drops_moved (c : ConcreteState) (h : c ≠ .liveOwned) :
    (runExitCleanup .conditionalDrop c).2 = 0 := by
  cases c <;> simp [runExitCleanup] at h ⊢

theorem uniformSlot_rank_le_two (s : UniformSlot) :
    uniformSlotRank s ≤ 2 := by
  cases s <;> simp [uniformSlotRank]

theorem uniformSlot_rank_mono (s : UniformSlot) (o : Option UniformSlot) :
    uniformSlotRank s ≤ uniformSlotRank (mergeUniformSlot s o) := by
  by_cases h : mergeUniformSlot s o = s
  · rw [h]; exact Nat.le_refl _
  · exact Nat.le_of_lt (uniformSlot_rank_strict_on_change s o h)

end V2Kb1DropObligation
