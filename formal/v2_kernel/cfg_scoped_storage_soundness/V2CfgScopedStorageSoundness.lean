/-
  V2 Kernel Design-Time Proof — Explicit Scoped Storage Lifetime Soundness (Dual-Table T3)
  ========================================================================================
  Models the dual-table (`storage` + `values`) ownership & storage lifetime analysis matching
  `scripts/loan_kernel/rust/src/ownership.rs` (`FlowState { values, storage }`):
    - `storageLive i` requires `storage[i] = empty`, opens `storage[i] := present` & `values[i] := empty`.
    - `storageDead i` requires `storage[i] = present`, closes `storage[i] := empty` & `values[i] := empty`.
    - `init i` requires `storage[i] = present` AND `values[i] = empty`, sets `values[i] := present`.
    - `move i` requires `storage[i] = present` AND `values[i] = present`, sets `values[i] := empty`.
    - `replaceFresh i` requires `storage[i] = present`, sets `values[i] := present`.
    - `returnCheck` requires every scoped local (`scoped[i] = true`) to have `storage[i] = empty`.

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2CfgScopedStorageSoundness

inductive ConcSlot where
  | empty
  | present
  deriving DecidableEq, Repr

inductive AbsSlot where
  | empty
  | present
  | maybe
  deriving DecidableEq, Repr

def compatSlot : ConcSlot → AbsSlot → Prop
  | .empty, .empty => True
  | .empty, .maybe => True
  | .present, .present => True
  | .present, .maybe => True
  | _, _ => False

inductive ScopedOp where
  | storageLive (i : Nat)
  | storageDead (i : Nat)
  | init (i : Nat)
  | move (i : Nat)
  | replaceFresh (i : Nat)
  deriving DecidableEq, Repr

structure ConcDual where
  storage : List ConcSlot
  values : List ConcSlot
  deriving DecidableEq, Repr

structure AbsDual where
  storage : List AbsSlot
  values : List AbsSlot
  deriving DecidableEq, Repr

def getC (xs : List ConcSlot) (i : Nat) : ConcSlot := xs.getD i .empty
def getA (xs : List AbsSlot) (i : Nat) : AbsSlot := xs.getD i .empty

def setList {α : Type} : List α → Nat → α → List α
  | [], _, _ => []
  | _ :: xs, 0, v => v :: xs
  | x :: xs, k + 1, v => x :: setList xs k v

def compatVec (c : List ConcSlot) (a : List AbsSlot) : Prop :=
  c.length = a.length ∧ ∀ i, compatSlot (getC c i) (getA a i)

def compatDual (c : ConcDual) (a : AbsDual) : Prop :=
  compatVec c.storage a.storage ∧ compatVec c.values a.values

def checkConc (op : ScopedOp) (c : ConcDual) : Bool :=
  match op with
  | .storageLive i => getC c.storage i == .empty
  | .storageDead i => getC c.storage i == .present
  | .init i => (getC c.storage i == .present) && (getC c.values i == .empty)
  | .move i => (getC c.storage i == .present) && (getC c.values i == .present)
  | .replaceFresh i => getC c.storage i == .present

def checkAbs (op : ScopedOp) (a : AbsDual) : Bool :=
  match op with
  | .storageLive i => getA a.storage i == .empty
  | .storageDead i => getA a.storage i == .present
  | .init i => (getA a.storage i == .present) && (getA a.values i == .empty)
  | .move i => (getA a.storage i == .present) && (getA a.values i == .present)
  | .replaceFresh i => getA a.storage i == .present

def stepConc (op : ScopedOp) (c : ConcDual) : ConcDual :=
  match op with
  | .storageLive i => { storage := setList c.storage i .present, values := setList c.values i .empty }
  | .storageDead i => { storage := setList c.storage i .empty, values := setList c.values i .empty }
  | .init i => { c with values := setList c.values i .present }
  | .move i => { c with values := setList c.values i .empty }
  | .replaceFresh i => { c with values := setList c.values i .present }

def stepAbs (op : ScopedOp) (a : AbsDual) : AbsDual :=
  match op with
  | .storageLive i => { storage := setList a.storage i .present, values := setList a.values i .empty }
  | .storageDead i => { storage := setList a.storage i .empty, values := setList a.values i .empty }
  | .init i => { a with values := setList a.values i .present }
  | .move i => { a with values := setList a.values i .empty }
  | .replaceFresh i => { a with values := setList a.values i .present }

def acceptAbs : List ScopedOp → AbsDual → Bool
  | [], _ => true
  | op :: ops, a => checkAbs op a && acceptAbs ops (stepAbs op a)

def safeConc : List ScopedOp → ConcDual → Bool
  | [], _ => true
  | op :: ops, c => checkConc op c && safeConc ops (stepConc op c)

/-- Return-boundary scoped storage check: every scoped local `i` (`scoped[i] = true`)
    must have closed storage (`empty`) at `Return`. -/
def returnClosedAbs (scopedMask : List Bool) (a : AbsDual) : Prop :=
  ∀ i, scopedMask.getD i false = true → getA a.storage i = .empty

def returnClosedConc (scopedMask : List Bool) (c : ConcDual) : Prop :=
  ∀ i, scopedMask.getD i false = true → getC c.storage i = .empty

-- ============================================================================
-- Helper lemmas
-- ============================================================================

theorem setList_length {α : Type} (xs : List α) (i : Nat) (v : α) :
    (setList xs i v).length = xs.length := by
  induction xs generalizing i with
  | nil => rfl
  | cons x xs ih =>
    cases i with
    | zero => rfl
    | succ k => simp [setList, ih]

theorem getD_setList {α : Type} (xs : List α) (i j : Nat) (v d : α) :
    (setList xs i v).getD j d =
      if i = j ∧ i < xs.length then v else xs.getD j d := by
  induction xs generalizing i j with
  | nil => simp [setList, List.getD]
  | cons x xs ih =>
    cases i with
    | zero =>
      cases j with
      | zero => simp [setList, List.getD]
      | succ j' => simp [setList, List.getD]
    | succ i' =>
      cases j with
      | zero => simp [setList, List.getD]
      | succ j' =>
        simp only [setList, List.getD, List.get?_cons_succ, List.length_cons]
        have h := ih i' j'
        simp only [List.getD] at h
        rw [h]
        by_cases heq : i' = j' ∧ i' < xs.length
        · have h1 : Nat.succ i' = Nat.succ j' ∧ Nat.succ i' < xs.length + 1 :=
            ⟨congrArg Nat.succ heq.1, Nat.succ_lt_succ heq.2⟩
          simp [heq, h1]
        · have h2 : ¬(Nat.succ i' = Nat.succ j' ∧ Nat.succ i' < xs.length + 1) := by
            intro h
            exact heq ⟨Nat.succ.inj h.1, Nat.lt_of_succ_lt_succ h.2⟩
          simp [heq, h2]

theorem compat_empty_forces_conc (c : ConcSlot) (h : compatSlot c .empty) : c = .empty := by
  cases c <;> simp [compatSlot] at h <;> rfl

theorem compat_present_forces_conc (c : ConcSlot) (h : compatSlot c .present) : c = .present := by
  cases c <;> simp [compatSlot] at h <;> rfl

theorem setList_preserves_compatVec (c : List ConcSlot) (a : List AbsSlot)
    (i : Nat) (vc : ConcSlot) (va : AbsSlot)
    (hcomp : compatVec c a) (hv : compatSlot vc va) :
    compatVec (setList c i vc) (setList a i va) := by
  constructor
  · simp [setList_length, hcomp.1]
  · intro j
    unfold getC getA
    rw [getD_setList, getD_setList, hcomp.1]
    split
    · exact hv
    · exact hcomp.2 j

-- ============================================================================
-- Main Theorems: Dual-Table Check Soundness, Preservation, Trace & Return Closure
-- ============================================================================

theorem checkAbs_dual_sound (op : ScopedOp) (c : ConcDual) (a : AbsDual)
    (hcomp : compatDual c a) (hchk : checkAbs op a = true) :
    checkConc op c = true := by
  cases op with
  | storageLive i =>
    simp only [checkAbs, beq_iff_eq] at hchk
    have hs := hcomp.1.2 i
    rw [hchk] at hs
    simp [checkConc, compat_empty_forces_conc _ hs]
  | storageDead i | replaceFresh i =>
    simp only [checkAbs, beq_iff_eq] at hchk
    have hs := hcomp.1.2 i
    rw [hchk] at hs
    simp [checkConc, compat_present_forces_conc _ hs]
  | init i =>
    simp only [checkAbs, Bool.and_eq_true, beq_iff_eq] at hchk
    have hs := hcomp.1.2 i
    have hv := hcomp.2.2 i
    rw [hchk.1] at hs
    rw [hchk.2] at hv
    simp [checkConc, compat_present_forces_conc _ hs, compat_empty_forces_conc _ hv]
  | move i =>
    simp only [checkAbs, Bool.and_eq_true, beq_iff_eq] at hchk
    have hs := hcomp.1.2 i
    have hv := hcomp.2.2 i
    rw [hchk.1] at hs
    rw [hchk.2] at hv
    simp [checkConc, compat_present_forces_conc _ hs, compat_present_forces_conc _ hv]

theorem step_preserves_compatDual (op : ScopedOp) (c : ConcDual) (a : AbsDual)
    (hcomp : compatDual c a) :
    compatDual (stepConc op c) (stepAbs op a) := by
  cases op with
  | storageLive i =>
    exact ⟨setList_preserves_compatVec _ _ i .present .present hcomp.1 trivial,
           setList_preserves_compatVec _ _ i .empty .empty hcomp.2 trivial⟩
  | storageDead i =>
    exact ⟨setList_preserves_compatVec _ _ i .empty .empty hcomp.1 trivial,
           setList_preserves_compatVec _ _ i .empty .empty hcomp.2 trivial⟩
  | init i | replaceFresh i =>
    exact ⟨hcomp.1, setList_preserves_compatVec _ _ i .present .present hcomp.2 trivial⟩
  | move i =>
    exact ⟨hcomp.1, setList_preserves_compatVec _ _ i .empty .empty hcomp.2 trivial⟩

theorem trace_dual_soundness (ops : List ScopedOp) (c : ConcDual) (a : AbsDual)
    (hcomp : compatDual c a) (hacc : acceptAbs ops a = true) :
    safeConc ops c = true := by
  induction ops generalizing c a with
  | nil => rfl
  | cons op rest ih =>
    simp only [acceptAbs, Bool.and_eq_true] at hacc
    simp only [safeConc, Bool.and_eq_true]
    exact ⟨checkAbs_dual_sound op c a hcomp hacc.1,
           ih (stepConc op c) (stepAbs op a) (step_preserves_compatDual op c a hcomp) hacc.2⟩

theorem return_closed_sound (scopedMask : List Bool) (c : ConcDual) (a : AbsDual)
    (hcomp : compatDual c a) (habs : returnClosedAbs scopedMask a) :
    returnClosedConc scopedMask c := by
  intro i hsc
  have ha := habs i hsc
  have hc := hcomp.1.2 i
  rw [ha] at hc
  exact compat_empty_forces_conc _ hc

end V2CfgScopedStorageSoundness
