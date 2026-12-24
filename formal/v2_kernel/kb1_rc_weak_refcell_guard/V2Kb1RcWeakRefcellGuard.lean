/-
  V2 Kernel Design-Time Proof — KB1/KB4/KB6 `Rc`/`Weak` Drop Barriers & `RefCell` Guard Invariant
  ===============================================================================================
  Models:
    1. `Rc` vs `Weak` drop-policy & thread-binding axioms (§70 Z32.lk / C7.cap):
       - Strong `Rc` carries an observable `deinit` barrier when `Weak` exists (`EarlyDrop = false`),
         requiring a drop flag on single-branch move.
       - `Weak` only decrements weak count (`EarlyDrop = true`), allowing zero-flag early/compensation drop.
       - Neither `Rc` nor `Weak` is `Copyable`, `Transferable`, or `Shareable` (forbidden across `parallel suspend`).
    2. `RefCell` dynamic borrow-flag state machine (§71 Z33.lk):
       - Invariant `wfBorrow`: `!(exclusiveHeld && sharedCount > 0)`.
       - `tryBorrowShared` / `tryBorrowMut` / `releaseShared` / `releaseMut` are total checked
         transitions returning `Option RefCellState` (rejecting underflow and double-release),
         preserving `wfBorrow`, blocking `RefCell` destruction while any guard is active,
         and round-tripping guard `deinit` to the exact prior borrow state.

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb1RcWeakRefcellGuard

inductive RcHandleKind where
  | rcStrong
  | weakRef
  deriving DecidableEq, Repr

structure HandlePolicy where
  earlyDrop : Bool
  copyable : Bool
  transferable : Bool
  shareable : Bool
  needsFlagOnSingleBranchMove : Bool
  deriving DecidableEq, Repr

def handlePolicy : RcHandleKind → HandlePolicy
  | .rcStrong =>
    { earlyDrop := false
    , copyable := false
    , transferable := false
    , shareable := false
    , needsFlagOnSingleBranchMove := true
    }
  | .weakRef =>
    { earlyDrop := true
    , copyable := false
    , transferable := false
    , shareable := false
    , needsFlagOnSingleBranchMove := false
    }

/-- Dynamic borrow-flag state of a `RefCell` runtime cell (§71). -/
structure RefCellState where
  sharedCount : Nat
  exclusiveHeld : Bool
  deriving DecidableEq, Repr

/-- Mutual-exclusion invariant: an exclusive `RefMut` guard and any shared `Ref` guard
    can NEVER coexist simultaneously. -/
def wfRefCell (s : RefCellState) : Prop :=
  s.exclusiveHeld = true → s.sharedCount = 0

def tryBorrowShared (s : RefCellState) : Option RefCellState :=
  if s.exclusiveHeld then none
  else some { s with sharedCount := s.sharedCount + 1 }

def tryBorrowMut (s : RefCellState) : Option RefCellState :=
  if s.exclusiveHeld || s.sharedCount != 0 then none
  else some { s with exclusiveHeld := true }

/-- Checked shared guard release: rejects underflow (`sharedCount == 0`). -/
def releaseShared (s : RefCellState) : Option RefCellState :=
  if s.sharedCount == 0 then none
  else some { s with sharedCount := s.sharedCount - 1 }

/-- Checked exclusive guard release: rejects double-release (`exclusiveHeld == false`). -/
def releaseMut (s : RefCellState) : Option RefCellState :=
  if !s.exclusiveHeld then none
  else some { s with exclusiveHeld := false }

/-- `RefCell` itself may only be destroyed when zero guards (`Ref` / `RefMut`) are live. -/
def canDropRefCell (s : RefCellState) : Bool :=
  !s.exclusiveHeld && (s.sharedCount == 0)

-- ============================================================================
-- Theorem 1–2: `Rc` vs `Weak` drop barrier & parallel-transfer prohibition
-- ============================================================================

theorem rc_vs_weak_drop_barrier :
    (handlePolicy .rcStrong).earlyDrop = false ∧
    (handlePolicy .rcStrong).needsFlagOnSingleBranchMove = true ∧
    (handlePolicy .weakRef).earlyDrop = true ∧
    (handlePolicy .weakRef).needsFlagOnSingleBranchMove = false := by
  exact ⟨rfl, rfl, rfl, rfl⟩

theorem rc_and_weak_never_copyable_or_parallel_safe (k : RcHandleKind) :
    (handlePolicy k).copyable = false ∧
    (handlePolicy k).transferable = false ∧
    (handlePolicy k).shareable = false := by
  cases k <;> exact ⟨rfl, rfl, rfl⟩

-- ============================================================================
-- Theorem 3–11: `RefCell` dynamic borrow mutual exclusion, checked release & drop guard
-- ============================================================================

theorem tryBorrowShared_preserves_wf (s s' : RefCellState)
    (h : tryBorrowShared s = some s') :
    wfRefCell s' := by
  unfold tryBorrowShared at h
  cases hex : s.exclusiveHeld
  · simp only [hex, Bool.false_eq_true, ↓reduceIte, Option.some.injEq] at h
    subst h
    intro hcontra
    simp [hex] at hcontra
  · simp [hex] at h

theorem tryBorrowMut_preserves_wf (s s' : RefCellState)
    (h : tryBorrowMut s = some s') :
    wfRefCell s' := by
  unfold tryBorrowMut at h
  cases hex : s.exclusiveHeld
  · cases hcnt : s.sharedCount
    · simp only [hex, hcnt, bne_self_eq_false, Bool.or_false, Bool.false_eq_true, ↓reduceIte, Option.some.injEq] at h
      subst h
      intro _
      rfl
    · simp [hex, hcnt] at h
  · simp [hex] at h

theorem releaseShared_preserves_wf (s s' : RefCellState) (hwf : wfRefCell s)
    (h : releaseShared s = some s') :
    wfRefCell s' := by
  unfold releaseShared at h
  cases hcnt : s.sharedCount
  · simp [hcnt] at h
  · simp only [hcnt, Nat.succ_ne_zero, beq_iff_eq, ↓reduceIte, Option.some.injEq] at h
    subst h
    intro hex
    have h0 := hwf hex
    omega

theorem releaseMut_preserves_wf (s s' : RefCellState)
    (h : releaseMut s = some s') :
    wfRefCell s' := by
  unfold releaseMut at h
  cases hex : s.exclusiveHeld
  · simp [hex] at h
  · simp only [hex, Bool.not_true, Bool.false_eq_true, ↓reduceIte, Option.some.injEq] at h
    subst h
    intro hcontra
    simp at hcontra

theorem releaseShared_rejects_underflow (s : RefCellState) (h : s.sharedCount = 0) :
    releaseShared s = none := by
  simp [releaseShared, h]

theorem releaseMut_rejects_double_release (s : RefCellState) (h : s.exclusiveHeld = false) :
    releaseMut s = none := by
  simp [releaseMut, h]

theorem refcell_drop_blocked_while_borrowed (s : RefCellState)
    (h : s.exclusiveHeld = true ∨ s.sharedCount > 0) :
    canDropRefCell s = false := by
  cases s with
  | mk cnt ex =>
    simp only at h
    rcases h with hex | hpos
    · simp [canDropRefCell, hex]
    · have hne : (cnt == 0) = false := beq_false_of_ne (by omega)
      simp [canDropRefCell, hne]

/-- Holding an exclusive `RefMut` guard blocks BOTH another `tryBorrowMut` and `tryBorrowShared`. -/
theorem exclusive_guard_blocks_all_borrows (s : RefCellState) (hex : s.exclusiveHeld = true) :
    tryBorrowMut s = none ∧ tryBorrowShared s = none := by
  simp [tryBorrowMut, tryBorrowShared, hex]

/-- Acquiring a `Ref` or `RefMut` guard and running its `deinit` (`releaseShared` / `releaseMut`)
    succeeds and restores the exact prior `RefCellState`. -/
theorem guard_acquire_and_deinit_roundtrip (s s' : RefCellState) :
    (tryBorrowShared s = some s' → releaseShared s' = some s) ∧
    (tryBorrowMut s = some s' → releaseMut s' = some s) := by
  constructor
  · intro h
    unfold tryBorrowShared at h
    cases hex : s.exclusiveHeld
    · simp only [hex, Bool.false_eq_true, ↓reduceIte, Option.some.injEq] at h
      subst h
      cases s
      simp_all [releaseShared]
    · simp [hex] at h
  · intro h
    unfold tryBorrowMut at h
    cases hex : s.exclusiveHeld
    · cases hcnt : s.sharedCount
      · simp only [hex, hcnt, bne_self_eq_false, Bool.or_false, Bool.false_eq_true, ↓reduceIte, Option.some.injEq] at h
        subst h
        cases s
        simp_all [releaseMut]
      · simp [hex, hcnt] at h
    · simp [hex] at h

-- ============================================================================
-- Theorem 12–17: Exact drop/acquire characterizations and count transitions
-- ============================================================================

theorem canDropRefCell_iff (s : RefCellState) :
    canDropRefCell s = true ↔ s.exclusiveHeld = false ∧ s.sharedCount = 0 := by
  cases s with
  | mk cnt ex =>
    cases ex <;> simp [canDropRefCell]

theorem canDrop_implies_tryBorrowMut_some (s : RefCellState)
    (h : canDropRefCell s = true) :
    tryBorrowMut s = some { s with exclusiveHeld := true } := by
  have ⟨hex, hcnt⟩ := (canDropRefCell_iff s).mp h
  simp [tryBorrowMut, hex, hcnt]

theorem shared_guard_blocks_exclusive_borrow (s : RefCellState) (hpos : s.sharedCount > 0) :
    tryBorrowMut s = none := by
  have hne : (s.sharedCount != 0) = true := by
    simp [bne_iff_ne]
    omega
  simp [tryBorrowMut, hne]

theorem tryBorrowShared_increments_sharedCount (s s' : RefCellState)
    (h : tryBorrowShared s = some s') :
    s'.sharedCount = s.sharedCount + 1 ∧ s'.exclusiveHeld = false := by
  unfold tryBorrowShared at h
  cases hex : s.exclusiveHeld
  · simp only [hex, Bool.false_eq_true, ↓reduceIte, Option.some.injEq] at h
    subst h
    exact ⟨rfl, rfl⟩
  · simp [hex] at h

theorem releaseShared_decrements_sharedCount (s s' : RefCellState)
    (h : releaseShared s = some s') :
    s'.sharedCount + 1 = s.sharedCount ∧ s'.exclusiveHeld = s.exclusiveHeld := by
  unfold releaseShared at h
  cases hcnt : s.sharedCount
  · simp [hcnt] at h
  · simp only [hcnt, Nat.succ_ne_zero, beq_iff_eq, ↓reduceIte, Option.some.injEq] at h
    subst h
    exact ⟨by simp [hcnt], rfl⟩

theorem fresh_refcell_wf_and_droppable :
    wfRefCell { sharedCount := 0, exclusiveHeld := false } ∧
    canDropRefCell { sharedCount := 0, exclusiveHeld := false } = true := by
  constructor
  · intro h; cases h
  · rfl

-- ============================================================================
-- Theorem 18–23: Exact transition postconditions & drop-blocking corollaries
-- ============================================================================

theorem tryBorrowShared_some_iff (s : RefCellState) :
    tryBorrowShared s = some { s with sharedCount := s.sharedCount + 1 } ↔
      s.exclusiveHeld = false := by
  cases s with
  | mk cnt ex =>
    cases ex <;> simp [tryBorrowShared]

theorem tryBorrowMut_sets_exclusive (s s' : RefCellState)
    (h : tryBorrowMut s = some s') :
    s'.exclusiveHeld = true ∧ s'.sharedCount = 0 := by
  unfold tryBorrowMut at h
  cases hex : s.exclusiveHeld
  · cases hcnt : s.sharedCount
    · simp only [hex, hcnt, bne_self_eq_false, Bool.or_false, Bool.false_eq_true, ↓reduceIte,
        Option.some.injEq] at h
      subst h
      exact ⟨rfl, rfl⟩
    · simp [hex, hcnt] at h
  · simp [hex] at h

theorem releaseMut_clears_exclusive (s s' : RefCellState)
    (h : releaseMut s = some s') :
    s'.exclusiveHeld = false ∧ s'.sharedCount = s.sharedCount := by
  unfold releaseMut at h
  cases hex : s.exclusiveHeld
  · simp [hex] at h
  · simp only [hex, Bool.not_true, Bool.false_eq_true, ↓reduceIte, Option.some.injEq] at h
    subst h
    exact ⟨rfl, rfl⟩

theorem canDrop_after_releaseMut_of_wf (s s' : RefCellState)
    (hwf : wfRefCell s) (h : releaseMut s = some s') :
    canDropRefCell s' = true := by
  have ⟨hex', hcnt'⟩ := releaseMut_clears_exclusive s s' h
  unfold releaseMut at h
  cases hex : s.exclusiveHeld
  · simp [hex] at h
  · have hzero : s.sharedCount = 0 := hwf hex
    rw [canDropRefCell_iff]
    exact ⟨hex', hcnt'.trans hzero⟩

theorem tryBorrowShared_blocks_canDrop (s s' : RefCellState)
    (h : tryBorrowShared s = some s') :
    canDropRefCell s' = false := by
  have ⟨hinc, _⟩ := tryBorrowShared_increments_sharedCount s s' h
  exact refcell_drop_blocked_while_borrowed s' (Or.inr (by omega))

theorem tryBorrowMut_blocks_canDrop (s s' : RefCellState)
    (h : tryBorrowMut s = some s') :
    canDropRefCell s' = false := by
  have ⟨hex', _⟩ := tryBorrowMut_sets_exclusive s s' h
  exact refcell_drop_blocked_while_borrowed s' (Or.inl hex')

end V2Kb1RcWeakRefcellGuard
