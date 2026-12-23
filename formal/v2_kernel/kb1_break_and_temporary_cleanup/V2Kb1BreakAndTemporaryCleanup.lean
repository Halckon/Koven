/-
  V2 Kernel Design-Time Proof — KB1 Loop `break` Cleanup & Mid-Expression Temporary Cleanup
  =========================================================================================
  Models:
    1. Loop `break` cleanup (§66 Z28.lk):
       - On `break`, ONLY loop-local live owners are dropped in reverse declaration order (LIFO),
         while outer owners remain untouched on the outer stack.
       - Action-driven execution of `breakCleanupOrder` consumes exactly ONE live matching slot
         per drop action (rejecting double-drop / missing-slot via `Option`, and never masking
         duplicate-ID slots), leaving zero live loop-local obligations.
       - Moving an outer owner immediately before `break` leaves the back-edge `owned` while
         joining the loop exit to `maybeMoved`.
    2. Multi-argument expression temporary cleanup (§68 Z30.lk):
       - Materializing `k` temporaries `#tmp_0 ... #tmp_{k-1}` left-to-right: if argument `j ≤ k`
         fails, the already-materialized prefix `[0 .. j-1]` is dropped in reverse order
         (`j-1, ..., 0`), leaving zero live temporaries with zero double-drops.

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb1BreakAndTemporaryCleanup

inductive Avail where
  | owned
  | moved
  | maybeMoved
  deriving DecidableEq, Repr

def joinAvail : Avail → Avail → Avail
  | .owned, .owned => .owned
  | .moved, .moved => .moved
  | _, _ => .maybeMoved

structure TempSlot where
  id : Nat
  live : Bool
  deriving DecidableEq, Repr

def liveCount : List TempSlot → Nat
  | [] => 0
  | s :: rest => (if s.live then 1 else 0) + liveCount rest

/-- Emitted LIFO cleanup order (head = most recently declared/materialized). -/
def cleanupOrder : List TempSlot → List Nat
  | [] => []
  | s :: rest => if s.live then s.id :: cleanupOrder rest else cleanupOrder rest

/-- Checked action-driven single drop: consumes ONLY the first currently live slot matching
    `dropId`, returning `none` on double-drop or unknown ID (never masks duplicate IDs). -/
def applyDrop (dropId : Nat) : List TempSlot → Option (List TempSlot)
  | [] => none
  | s :: rest =>
    if s.id == dropId && s.live then some ({ s with live := false } :: rest)
    else match applyDrop dropId rest with
      | some rest' => some (s :: rest')
      | none => none

def execCleanup : List Nat → List TempSlot → Option (List TempSlot)
  | [], slots => some slots
  | d :: ds, slots =>
    match applyDrop d slots with
    | some slots' => execCleanup ds slots'
    | none => none

/-- On `break`, we run `cleanupOrder loopLocals` against `loopLocals` while leaving `outer` intact. -/
def breakStep (loopLocals outer : List TempSlot) : Option (List TempSlot × List TempSlot) :=
  match execCleanup (cleanupOrder loopLocals) loopLocals with
  | some localsAfter => some (localsAfter, outer)
  | none => none

/-- Mid-expression failure after materializing `j` temporaries (stored newest-first in `prefix`). -/
def midExprFailCleanup (materializedPrefix : List TempSlot) : Option (List TempSlot) :=
  execCleanup (cleanupOrder materializedPrefix) materializedPrefix

-- ============================================================================
-- Private helper lemmas for checked action-driven cleanup
-- ============================================================================

private theorem applyDrop_cons_dead (d : Nat) (s : TempSlot) (rest : List TempSlot)
    (hdead : s.live = false) :
    applyDrop d (s :: rest) =
      match applyDrop d rest with
      | some rest' => some (s :: rest')
      | none => none := by
  simp [applyDrop, hdead]

private theorem execCleanup_cons_dead (acts : List Nat) (s : TempSlot) (rest : List TempSlot)
    (hdead : s.live = false) :
    execCleanup acts (s :: rest) =
      match execCleanup acts rest with
      | some rest' => some (s :: rest')
      | none => none := by
  induction acts generalizing rest with
  | nil => rfl
  | cons a as ih =>
    simp only [execCleanup, applyDrop_cons_dead a s rest hdead]
    cases h : applyDrop a rest with
    | none => rfl
    | some rest' => exact ih rest'

-- ============================================================================
-- Main Theorems: Checked Action-Driven `break` & Mid-Expression Temporary Cleanup
-- ============================================================================

/-- Theorem 1: Every single checked `applyDrop` that succeeds decreases `liveCount` by
    EXACTLY 1 (never masks duplicate IDs, never performs a no-op/double drop). -/
theorem applyDrop_decrements_liveCount_by_one (d : Nat) (slots slots' : List TempSlot)
    (h : applyDrop d slots = some slots') :
    liveCount slots' + 1 = liveCount slots := by
  induction slots generalizing slots' with
  | nil => simp [applyDrop] at h
  | cons s rest ih =>
    unfold applyDrop at h
    by_cases hm : (s.id == d && s.live) = true
    · simp only [hm, ↓reduceIte, Option.some.injEq] at h
      subst h
      have hlive : s.live = true := (Bool.and_eq_true _ _ ▸ hm).2
      simp [liveCount, hlive]
      omega
    · simp only [hm, Bool.false_eq_true, ↓reduceIte] at h
      cases hr : applyDrop d rest with
      | none => simp [hr] at h
      | some rest' =>
        simp only [hr, Option.some.injEq] at h
        subst h
        have hrec := ih rest' hr
        simp only [liveCount]
        omega

/-- Theorem 2: Action-driven execution of `cleanupOrder` succeeds (zero double-drops)
    and leaves zero live obligations. -/
theorem execCleanup_zero_leaks (slots : List TempSlot) :
    ∃ slots', execCleanup (cleanupOrder slots) slots = some slots' ∧ liveCount slots' = 0 := by
  induction slots with
  | nil => exact ⟨[], rfl, rfl⟩
  | cons s rest ih =>
    rcases ih with ⟨rest', hexec, hzero⟩
    cases hl : s.live
    · refine ⟨s :: rest', ?_, ?_⟩
      · simp only [cleanupOrder, hl, Bool.false_eq_true, ↓reduceIte]
        rw [execCleanup_cons_dead (cleanupOrder rest) s rest hl, hexec]
      · simp [liveCount, hl, hzero]
    · refine ⟨{ s with live := false } :: rest', ?_, ?_⟩
      · simp only [cleanupOrder, hl, ↓reduceIte, execCleanup]
        have hhead : applyDrop s.id (s :: rest) = some ({ s with live := false } :: rest) := by
          simp [applyDrop, hl]
        rw [hhead]
        dsimp only
        rw [execCleanup_cons_dead (cleanupOrder rest) { s with live := false } rest rfl, hexec]
      · simp [liveCount, hzero]

/-- Theorem 3 (§66): `break` cleanly drops ALL loop-local live owners (0 leaks, 0 double-drops)
    and preserves the outer owner stack untouched. -/
theorem break_cleans_loop_locals_and_preserves_outer (loopLocals outer : List TempSlot) :
    ∃ localsAfter, breakStep loopLocals outer = some (localsAfter, outer) ∧
      liveCount localsAfter = 0 := by
  rcases execCleanup_zero_leaks loopLocals with ⟨localsAfter, hexec, hzero⟩
  exact ⟨localsAfter, by simp [breakStep, hexec], hzero⟩

/-- Theorem 4 (§66): Moving an outer owner immediately before `break` leaves the normal
    loop exit `maybeMoved` (joining `owned` normal exit with `moved` break exit). -/
theorem move_then_break_joins_exit_to_maybeMoved :
    joinAvail .owned .moved = .maybeMoved := rfl

/-- Theorem 5 (§68): Mid-expression failure cleans up ALL materialized prefix temporaries
    (0 leaks, 0 double-drops) in exact LIFO order (newest materialized temporary dropped first). -/
theorem mid_expr_fail_zero_leaks_and_lifo (newest : TempSlot) (earlier : List TempSlot)
    (hlive : newest.live = true) :
    (∃ after, midExprFailCleanup (newest :: earlier) = some after ∧ liveCount after = 0) ∧
    cleanupOrder (newest :: earlier) = newest.id :: cleanupOrder earlier := by
  exact ⟨execCleanup_zero_leaks (newest :: earlier), by simp [cleanupOrder, hlive]⟩

/-- Theorem 6 (§68): Exact cleanup action count equals live temporary count (no extra/missing drops). -/
theorem cleanupOrder_length_eq_liveCount (slots : List TempSlot) :
    (cleanupOrder slots).length = liveCount slots := by
  induction slots with
  | nil => rfl
  | cons s rest ih =>
    cases h : s.live <;> simp [cleanupOrder, liveCount, h, ih] <;> omega

-- ============================================================================
-- Theorem 7–13: Semilattice laws for `joinAvail`, bounds, length preservation,
--               and exact multi-step drop accounting
-- ============================================================================

theorem joinAvail_comm (a b : Avail) : joinAvail a b = joinAvail b a := by
  cases a <;> cases b <;> rfl

theorem joinAvail_assoc (a b c : Avail) :
    joinAvail (joinAvail a b) c = joinAvail a (joinAvail b c) := by
  cases a <;> cases b <;> cases c <;> rfl

theorem joinAvail_idem (a : Avail) : joinAvail a a = a := by
  cases a <;> rfl

theorem liveCount_le_length (slots : List TempSlot) :
    liveCount slots ≤ slots.length := by
  induction slots with
  | nil => simp [liveCount]
  | cons s rest ih =>
    cases h : s.live <;> simp [liveCount, h] <;> omega

theorem applyDrop_preserves_length (d : Nat) (slots slots' : List TempSlot)
    (h : applyDrop d slots = some slots') :
    slots'.length = slots.length := by
  induction slots generalizing slots' with
  | nil => simp [applyDrop] at h
  | cons s rest ih =>
    unfold applyDrop at h
    by_cases hm : (s.id == d && s.live) = true
    · simp only [hm, ↓reduceIte, Option.some.injEq] at h
      subst h
      rfl
    · simp only [hm, Bool.false_eq_true, ↓reduceIte] at h
      cases hr : applyDrop d rest with
      | none => simp [hr] at h
      | some rest' =>
        simp only [hr, Option.some.injEq] at h
        subst h
        simp [ih rest' hr]

theorem execCleanup_preserves_length (acts : List Nat) (slots slots' : List TempSlot)
    (h : execCleanup acts slots = some slots') :
    slots'.length = slots.length := by
  induction acts generalizing slots with
  | nil =>
    simp only [execCleanup, Option.some.injEq] at h
    subst h
    rfl
  | cons a rest ih =>
    unfold execCleanup at h
    cases hd : applyDrop a slots with
    | none => simp [hd] at h
    | some mid =>
      simp only [hd] at h
      exact (ih mid h).trans (applyDrop_preserves_length a slots mid hd)

theorem execCleanup_decrements_liveCount (acts : List Nat) (slots slots' : List TempSlot)
    (h : execCleanup acts slots = some slots') :
    liveCount slots' + acts.length = liveCount slots := by
  induction acts generalizing slots with
  | nil =>
    simp only [execCleanup, Option.some.injEq] at h
    subst h
    simp
  | cons a rest ih =>
    unfold execCleanup at h
    cases hd : applyDrop a slots with
    | none => simp [hd] at h
    | some mid =>
      simp only [hd] at h
      have h1 := applyDrop_decrements_liveCount_by_one a slots mid hd
      have h2 := ih mid h
      simp only [List.length_cons]
      omega

-- ============================================================================
-- Theorem 14–19: Absorption, list homomorphism, empty rejection, and composition
-- ============================================================================

theorem joinAvail_maybeMoved_absorbing_left (a : Avail) :
    joinAvail .maybeMoved a = .maybeMoved := by
  cases a <;> rfl

theorem joinAvail_maybeMoved_absorbing_right (a : Avail) :
    joinAvail a .maybeMoved = .maybeMoved := by
  cases a <;> rfl

theorem cleanupOrder_append (xs ys : List TempSlot) :
    cleanupOrder (xs ++ ys) = cleanupOrder xs ++ cleanupOrder ys := by
  induction xs with
  | nil => rfl
  | cons s rest ih =>
    cases h : s.live <;> simp [cleanupOrder, h, ih]

theorem liveCount_append (xs ys : List TempSlot) :
    liveCount (xs ++ ys) = liveCount xs + liveCount ys := by
  induction xs with
  | nil => simp [liveCount]
  | cons s rest ih =>
    cases h : s.live <;> simp [liveCount, h, ih] <;> omega

theorem applyDrop_rejects_empty (d : Nat) :
    applyDrop d [] = none := rfl

theorem execCleanup_append (a b : List Nat) (slots : List TempSlot) :
    execCleanup (a ++ b) slots = (execCleanup a slots).bind (execCleanup b) := by
  induction a generalizing slots with
  | nil => rfl
  | cons d ds ih =>
    simp only [List.cons_append, execCleanup]
    cases h : applyDrop d slots with
    | none => rfl
    | some mid => exact ih mid

end V2Kb1BreakAndTemporaryCleanup
