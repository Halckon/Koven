/-
  V2 Kernel Design-Time Proof — KB1 Loop `break` Cleanup & Mid-Expression Temporary Cleanup
  =========================================================================================
  Models:
    1. Loop `break` cleanup (§66 Z28.lk):
       - On `break`, ONLY loop-local live owners are dropped in reverse declaration order (LIFO),
         while outer owners remain untouched on the outer stack.
       - Action-driven execution of `breakCleanupOrder` leaves zero live loop-local obligations.
       - Moving an outer owner immediately before `break` leaves the back-edge `owned` while
         joining the loop exit to `maybeMoved`.
    2. Multi-argument expression temporary cleanup (§68 Z30.lk):
       - Materializing `k` temporaries `#tmp_0 ... #tmp_{k-1}` left-to-right: if argument `j ≤ k`
         fails, the already-materialized prefix `[0 .. j-1]` is dropped in reverse order
         (`j-1, ..., 0`), leaving zero live temporaries and never touching unmaterialized `[j .. k-1]`.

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

/-- Action-driven single drop: clears `live` ONLY for slots matching `dropId`. -/
def applyDrop (dropId : Nat) : List TempSlot → List TempSlot
  | [] => []
  | s :: rest =>
    if s.id == dropId then { s with live := false } :: applyDrop dropId rest
    else s :: applyDrop dropId rest

def execCleanup : List Nat → List TempSlot → List TempSlot
  | [], slots => slots
  | d :: ds, slots => execCleanup ds (applyDrop d slots)

/-- On `break`, we run `cleanupOrder loopLocals` against `loopLocals` while leaving `outer` intact. -/
def breakStep (loopLocals outer : List TempSlot) : List TempSlot × List TempSlot :=
  (execCleanup (cleanupOrder loopLocals) loopLocals, outer)

/-- Mid-expression failure after materializing `j` temporaries (stored newest-first in `prefix`). -/
def midExprFailCleanup (materializedPrefix : List TempSlot) : List TempSlot :=
  execCleanup (cleanupOrder materializedPrefix) materializedPrefix

-- ============================================================================
-- Helper lemmas for action-driven cleanup
-- ============================================================================

theorem execCleanup_cons_dead (acts : List Nat) (s : TempSlot) (rest : List TempSlot)
    (hdead : s.live = false) :
    liveCount (execCleanup acts (s :: rest)) = liveCount (execCleanup acts rest) := by
  induction acts generalizing s rest with
  | nil => simp [execCleanup, liveCount, hdead]
  | cons a as ih =>
    simp only [execCleanup]
    by_cases hid : (s.id == a) = true
    · have hs : applyDrop a (s :: rest) = { s with live := false } :: applyDrop a rest := by
        change (if s.id == a then { s with live := false } :: applyDrop a rest else s :: applyDrop a rest) = _
        simp [hid]
      rw [hs]
      exact ih { s with live := false } (applyDrop a rest) rfl
    · have hs : applyDrop a (s :: rest) = s :: applyDrop a rest := by
        change (if s.id == a then { s with live := false } :: applyDrop a rest else s :: applyDrop a rest) = _
        simp [hid]
      rw [hs]
      exact ih s (applyDrop a rest) hdead

theorem applyDrop_comm (a b : Nat) (slots : List TempSlot) :
    applyDrop a (applyDrop b slots) = applyDrop b (applyDrop a slots) := by
  induction slots with
  | nil => rfl
  | cons x xs ih =>
    by_cases h1 : (x.id == b) = true <;> by_cases h2 : (x.id == a) = true <;>
      simp [applyDrop, h1, h2, ih]

theorem liveCount_applyDrop_le (d : Nat) (slots : List TempSlot) :
    liveCount (applyDrop d slots) ≤ liveCount slots := by
  induction slots with
  | nil => exact Nat.le_refl 0
  | cons x xs ih =>
    by_cases hx : (x.id == d) = true
    · have hs : applyDrop d (x :: xs) = { x with live := false } :: applyDrop d xs := by
        change (if x.id == d then { x with live := false } :: applyDrop d xs else x :: applyDrop d xs) = _
        simp [hx]
      rw [hs]
      simp only [liveCount]
      cases x.live <;> simp <;> omega
    · have hs : applyDrop d (x :: xs) = x :: applyDrop d xs := by
        change (if x.id == d then { x with live := false } :: applyDrop d xs else x :: applyDrop d xs) = _
        simp [hx]
      rw [hs]
      simp only [liveCount]
      omega

theorem liveCount_execCleanup_applyDrop_le (d : Nat) (acts : List Nat) (slots : List TempSlot) :
    liveCount (execCleanup acts (applyDrop d slots)) ≤ liveCount (execCleanup acts slots) := by
  induction acts generalizing slots with
  | nil => exact liveCount_applyDrop_le d slots
  | cons a as ih =>
    simp only [execCleanup]
    rw [applyDrop_comm a d slots]
    exact ih (applyDrop a slots)

-- ============================================================================
-- Main Theorems: Action-Driven `break` & Mid-Expression Temporary Cleanup
-- ============================================================================

/-- Theorem 1: Action-driven execution of `cleanupOrder` leaves zero live obligations. -/
theorem execCleanup_zero_leaks (slots : List TempSlot) :
    liveCount (execCleanup (cleanupOrder slots) slots) = 0 := by
  induction slots with
  | nil => rfl
  | cons s rest ih =>
    cases hl : s.live
    · simp only [cleanupOrder, hl, Bool.false_eq_true, ↓reduceIte]
      rw [execCleanup_cons_dead (cleanupOrder rest) s rest hl]
      exact ih
    · simp only [cleanupOrder, hl, ↓reduceIte, execCleanup]
      have hhead : applyDrop s.id (s :: rest) = { s with live := false } :: applyDrop s.id rest := by
        change (if s.id == s.id then { s with live := false } :: applyDrop s.id rest else s :: applyDrop s.id rest) = _
        simp
      rw [hhead, execCleanup_cons_dead (cleanupOrder rest) _ _ rfl]
      have hle := liveCount_execCleanup_applyDrop_le s.id (cleanupOrder rest) rest
      omega

/-- Theorem 2 (§66): `break` cleans up ALL loop-local live owners (0 leaks) and preserves
    the outer owner stack untouched. -/
theorem break_cleans_loop_locals_and_preserves_outer (loopLocals outer : List TempSlot) :
    let (localsAfter, outerAfter) := breakStep loopLocals outer
    liveCount localsAfter = 0 ∧ outerAfter = outer := by
  exact ⟨execCleanup_zero_leaks loopLocals, rfl⟩

/-- Theorem 3 (§66): Moving an outer owner immediately before `break` leaves the normal
    loop exit `maybeMoved` (joining `owned` normal exit with `moved` break exit). -/
theorem move_then_break_joins_exit_to_maybeMoved :
    joinAvail .owned .moved = .maybeMoved := rfl

/-- Theorem 4 (§68): Mid-expression failure cleans up ALL materialized prefix temporaries
    (0 leaks) in exact LIFO order (newest materialized temporary dropped first). -/
theorem mid_expr_fail_zero_leaks_and_lifo (newest : TempSlot) (earlier : List TempSlot)
    (hlive : newest.live = true) :
    liveCount (midExprFailCleanup (newest :: earlier)) = 0 ∧
    cleanupOrder (newest :: earlier) = newest.id :: cleanupOrder earlier := by
  exact ⟨execCleanup_zero_leaks (newest :: earlier), by simp [cleanupOrder, hlive]⟩

/-- Theorem 5 (§68): Exact cleanup action count equals live temporary count (no extra/missing drops). -/
theorem cleanupOrder_length_eq_liveCount (slots : List TempSlot) :
    (cleanupOrder slots).length = liveCount slots := by
  induction slots with
  | nil => rfl
  | cons s rest ih =>
    cases h : s.live <;> simp [cleanupOrder, liveCount, h, ih] <;> omega

end V2Kb1BreakAndTemporaryCleanup
