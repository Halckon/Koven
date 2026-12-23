/-
  V2 Kernel Design-Time Proof — Explicit Scoped Storage Lifetime Soundness (Dual-Table T3)
  ========================================================================================
  Models the dual-table (`storage` + `values`) ownership & storage lifetime analysis matching
  the owned move-only subset of `crates/lang-frontend-kernel/src/ownership.rs` (no held loans):
    - `storageLive i` requires `storage[i] = empty`, opens `storage[i] := present` & `values[i] := empty`.
    - `storageDead i` requires `storage[i] = present`, closes `storage[i] := empty` & `values[i] := empty`.
    - `init i` requires `storage[i] = present` AND `values[i] = empty`, sets `values[i] := present`.
    - `move i` requires `storage[i] = present` AND `values[i] = present`, sets `values[i] := empty`.
    - `replaceFresh i` requires `storage[i] = present`, sets `values[i] := present`.
    - `replaceFrom dst src` requires `storage[dst] = present`, `storage[src] = present`, and
      `values[src] = present`; clears `values[src] := empty` then sets `values[dst] := present`
      (preserving `values[dst] := present` on self-assign `dst == src`).
    - `transfer dst src` also requires an empty destination. This models successful
      Transfer and BindOwn after structural validation, not their error recovery.
    - `joinDual` merges two abstract dual states pointwise on both `storage` and `values`,
      preserving concrete compatibility (`compatDual`).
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

def joinSlot : AbsSlot → AbsSlot → AbsSlot
  | .empty, .empty => .empty
  | .present, .present => .present
  | _, _ => .maybe

def joinVec : List AbsSlot → List AbsSlot → List AbsSlot
  | [], _ => []
  | _, [] => []
  | x :: xs, y :: ys => joinSlot x y :: joinVec xs ys

inductive ScopedOp where
  | storageLive (i : Nat)
  | storageDead (i : Nat)
  | init (i : Nat)
  | move (i : Nat)
  | replaceFresh (i : Nat)
  | replaceFrom (dst src : Nat)
  | transfer (dst src : Nat)
  deriving DecidableEq, Repr

structure ConcDual where
  storage : List ConcSlot
  values : List ConcSlot
  deriving DecidableEq, Repr

structure AbsDual where
  storage : List AbsSlot
  values : List AbsSlot
  deriving DecidableEq, Repr

def joinDual (a b : AbsDual) : AbsDual :=
  { storage := joinVec a.storage b.storage, values := joinVec a.values b.values }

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
  | .replaceFrom dst src =>
    (getC c.storage dst == .present) &&
    (getC c.storage src == .present) &&
    (getC c.values src == .present)
  | .transfer dst src =>
    (getC c.storage dst == .present) && (getC c.values dst == .empty) &&
    (getC c.storage src == .present) && (getC c.values src == .present)

def checkAbs (op : ScopedOp) (a : AbsDual) : Bool :=
  match op with
  | .storageLive i => getA a.storage i == .empty
  | .storageDead i => getA a.storage i == .present
  | .init i => (getA a.storage i == .present) && (getA a.values i == .empty)
  | .move i => (getA a.storage i == .present) && (getA a.values i == .present)
  | .replaceFresh i => getA a.storage i == .present
  | .replaceFrom dst src =>
    (getA a.storage dst == .present) &&
    (getA a.storage src == .present) &&
    (getA a.values src == .present)
  | .transfer dst src =>
    (getA a.storage dst == .present) && (getA a.values dst == .empty) &&
    (getA a.storage src == .present) && (getA a.values src == .present)

def stepConc (op : ScopedOp) (c : ConcDual) : ConcDual :=
  match op with
  | .storageLive i => { storage := setList c.storage i .present, values := setList c.values i .empty }
  | .storageDead i => { storage := setList c.storage i .empty, values := setList c.values i .empty }
  | .init i => { c with values := setList c.values i .present }
  | .move i => { c with values := setList c.values i .empty }
  | .replaceFresh i => { c with values := setList c.values i .present }
  | .replaceFrom dst src | .transfer dst src =>
    { c with values := setList (setList c.values src .empty) dst .present }

def stepAbs (op : ScopedOp) (a : AbsDual) : AbsDual :=
  match op with
  | .storageLive i => { storage := setList a.storage i .present, values := setList a.values i .empty }
  | .storageDead i => { storage := setList a.storage i .empty, values := setList a.values i .empty }
  | .init i => { a with values := setList a.values i .present }
  | .move i => { a with values := setList a.values i .empty }
  | .replaceFresh i => { a with values := setList a.values i .present }
  | .replaceFrom dst src | .transfer dst src =>
    { a with values := setList (setList a.values src .empty) dst .present }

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

private theorem compatSlot_join_left (c : ConcSlot) (a b : AbsSlot)
    (h : compatSlot c a) : compatSlot c (joinSlot a b) := by
  cases c <;> cases a <;> cases b <;> simp_all [compatSlot, joinSlot]

private theorem compatSlot_join_right (c : ConcSlot) (a b : AbsSlot)
    (h : compatSlot c b) : compatSlot c (joinSlot a b) := by
  cases c <;> cases a <;> cases b <;> simp_all [compatSlot, joinSlot]

private theorem joinVec_length (a b : List AbsSlot) (hlen : a.length = b.length) :
    (joinVec a b).length = a.length := by
  induction a generalizing b with
  | nil => cases b <;> simp [joinVec] at hlen ⊢
  | cons x xs ih =>
    cases b with
    | nil => simp at hlen
    | cons y ys =>
      simp only [List.length_cons] at hlen
      simp [joinVec, ih ys (Nat.succ.inj hlen)]

private theorem getA_joinVec (a b : List AbsSlot) (hlen : a.length = b.length) (i : Nat) :
    getA (joinVec a b) i = joinSlot (getA a i) (getA b i) := by
  induction a generalizing b i with
  | nil =>
    cases b with
    | nil => simp [joinVec, getA, List.getD, joinSlot]
    | cons _ _ => simp at hlen
  | cons x xs ih =>
    cases b with
    | nil => simp at hlen
    | cons y ys =>
      simp only [List.length_cons] at hlen
      cases i with
      | zero => simp [joinVec, getA, List.getD]
      | succ k =>
        simp only [joinVec, getA, List.getD, List.get?_cons_succ]
        exact ih ys (Nat.succ.inj hlen) k

private theorem compatVec_join_left (c : List ConcSlot) (a b : List AbsSlot)
    (hcomp : compatVec c a) (hlen : a.length = b.length) :
    compatVec c (joinVec a b) := by
  constructor
  · rw [joinVec_length a b hlen]; exact hcomp.1
  · intro i
    rw [getA_joinVec a b hlen i]
    exact compatSlot_join_left _ _ _ (hcomp.2 i)

private theorem compatVec_join_right (c : List ConcSlot) (a b : List AbsSlot)
    (hcomp : compatVec c b) (hlen : a.length = b.length) :
    compatVec c (joinVec a b) := by
  constructor
  · rw [joinVec_length a b hlen, hlen]; exact hcomp.1
  · intro i
    rw [getA_joinVec a b hlen i]
    exact compatSlot_join_right _ _ _ (hcomp.2 i)

-- ============================================================================
-- Main Theorems: Dual-Table Check Soundness, Preservation, Join, Trace & Return Closure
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
  | transfer dst src =>
    simp only [checkAbs, Bool.and_eq_true, beq_iff_eq] at hchk
    rcases hchk with ⟨⟨⟨hd, he⟩, hs⟩, hv⟩
    simp [checkConc,
      compat_present_forces_conc _ (hd ▸ hcomp.1.2 dst),
      compat_empty_forces_conc _ (he ▸ hcomp.2.2 dst),
      compat_present_forces_conc _ (hs ▸ hcomp.1.2 src),
      compat_present_forces_conc _ (hv ▸ hcomp.2.2 src)]
  | replaceFrom dst src =>
    simp only [checkAbs, Bool.and_eq_true, beq_iff_eq] at hchk
    have hsd := hcomp.1.2 dst
    have hss := hcomp.1.2 src
    have hvs := hcomp.2.2 src
    rw [hchk.1.1] at hsd
    rw [hchk.1.2] at hss
    rw [hchk.2] at hvs
    simp [checkConc,
      compat_present_forces_conc _ hsd,
      compat_present_forces_conc _ hss,
      compat_present_forces_conc _ hvs]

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
  | replaceFrom dst src | transfer dst src =>
    have h1 := setList_preserves_compatVec _ _ src .empty .empty hcomp.2 trivial
    exact ⟨hcomp.1, setList_preserves_compatVec _ _ dst .present .present h1 trivial⟩

/-- CFG branch join preserves concrete compatibility for the left predecessor on BOTH tables. -/
theorem compatDual_join_left (c : ConcDual) (a b : AbsDual)
    (hcomp : compatDual c a)
    (hs : a.storage.length = b.storage.length)
    (hv : a.values.length = b.values.length) :
    compatDual c (joinDual a b) :=
  ⟨compatVec_join_left c.storage a.storage b.storage hcomp.1 hs,
   compatVec_join_left c.values a.values b.values hcomp.2 hv⟩

/-- CFG branch join preserves concrete compatibility for the right predecessor on BOTH tables. -/
theorem compatDual_join_right (c : ConcDual) (a b : AbsDual)
    (hcomp : compatDual c b)
    (hs : a.storage.length = b.storage.length)
    (hv : a.values.length = b.values.length) :
    compatDual c (joinDual a b) :=
  ⟨compatVec_join_right c.storage a.storage b.storage hcomp.1 hs,
   compatVec_join_right c.values a.values b.values hcomp.2 hv⟩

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

/-- A finite path may encounter any number of equal-width joins between
    operations. This is a path certificate, not an implementation of graph traversal. -/
inductive CheckedPath (mask : List Bool) : AbsDual → List ScopedOp → Prop where
  | done {a} : returnClosedAbs mask a → CheckedPath mask a []
  | step {op a ops} : checkAbs op a = true → CheckedPath mask (stepAbs op a) ops →
      CheckedPath mask a (op :: ops)
  | joinLeft {a b : AbsDual} {ops} : a.storage.length = b.storage.length →
      a.values.length = b.values.length → CheckedPath mask (joinDual a b) ops →
      CheckedPath mask a ops
  | joinRight {a b : AbsDual} {ops} : a.storage.length = b.storage.length →
      a.values.length = b.values.length → CheckedPath mask (joinDual a b) ops →
      CheckedPath mask b ops

theorem t3_joined_path_sound (mask : List Bool) (a : AbsDual) (ops : List ScopedOp)
    (h : CheckedPath mask a ops) (c : ConcDual) (hc : compatDual c a) :
    safeConc ops c = true ∧ returnClosedConc mask (ops.foldl (fun s op => stepConc op s) c) := by
  induction h generalizing c with
  | done hret => exact ⟨rfl, return_closed_sound _ _ _ hc hret⟩
  | @step op a ops hchk _ ih =>
    have hnext := ih _ (step_preserves_compatDual op c a hc)
    simp only [safeConc, Bool.and_eq_true, List.foldl]
    exact ⟨⟨checkAbs_dual_sound _ _ _ hc hchk, hnext.1⟩, hnext.2⟩
  | joinLeft hs hv _ ih => exact ih c (compatDual_join_left _ _ _ hc hs hv)
  | joinRight hs hv _ ih => exact ih c (compatDual_join_right _ _ _ hc hs hv)

-- ============================================================================
-- Algebraic Join-Lattice & Length-Preservation Laws (Merge-Order Independence)
-- ============================================================================

theorem joinSlot_comm (a b : AbsSlot) : joinSlot a b = joinSlot b a := by
  cases a <;> cases b <;> rfl

theorem joinSlot_idemp (a : AbsSlot) : joinSlot a a = a := by
  cases a <;> rfl

theorem joinVec_comm (a b : List AbsSlot) : joinVec a b = joinVec b a := by
  induction a generalizing b with
  | nil => cases b <;> rfl
  | cons x xs ih =>
    cases b with
    | nil => rfl
    | cons y ys => simp [joinVec, joinSlot_comm, ih]

theorem joinVec_idemp (a : List AbsSlot) : joinVec a a = a := by
  induction a with
  | nil => rfl
  | cons x xs ih => simp [joinVec, joinSlot_idemp, ih]

theorem joinDual_comm (a b : AbsDual) : joinDual a b = joinDual b a := by
  cases a; cases b
  simp [joinDual, joinVec_comm]

theorem joinDual_idemp (a : AbsDual) : joinDual a a = a := by
  cases a
  simp [joinDual, joinVec_idemp]

theorem stepAbs_preserves_lengths (op : ScopedOp) (a : AbsDual) :
    (stepAbs op a).storage.length = a.storage.length ∧
    (stepAbs op a).values.length = a.values.length := by
  cases op <;> simp [stepAbs, setList_length]

theorem stepConc_preserves_lengths (op : ScopedOp) (c : ConcDual) :
    (stepConc op c).storage.length = c.storage.length ∧
    (stepConc op c).values.length = c.values.length := by
  cases op <;> simp [stepConc, setList_length]

theorem trace_preserves_compatDual (ops : List ScopedOp) (c : ConcDual) (a : AbsDual)
    (hcomp : compatDual c a) :
    compatDual (ops.foldl (fun s op => stepConc op s) c)
               (ops.foldl (fun s op => stepAbs op s) a) := by
  induction ops generalizing c a with
  | nil => exact hcomp
  | cons op rest ih =>
    exact ih (stepConc op c) (stepAbs op a) (step_preserves_compatDual op c a hcomp)

-- ============================================================================
-- Associativity, Absorption, and Return-Closure Preservation Across Joins
-- ============================================================================

theorem joinSlot_assoc (a b c : AbsSlot) :
    joinSlot (joinSlot a b) c = joinSlot a (joinSlot b c) := by
  cases a <;> cases b <;> cases c <;> rfl

theorem joinSlot_maybe_absorbing_left (a : AbsSlot) : joinSlot .maybe a = .maybe := by
  cases a <;> rfl

theorem joinSlot_maybe_absorbing_right (a : AbsSlot) : joinSlot a .maybe = .maybe := by
  cases a <;> rfl

theorem joinVec_assoc (a b c : List AbsSlot) :
    joinVec (joinVec a b) c = joinVec a (joinVec b c) := by
  induction a generalizing b c with
  | nil => simp [joinVec]
  | cons x xs ih =>
    cases b with
    | nil => simp [joinVec]
    | cons y ys =>
      cases c with
      | nil => simp [joinVec]
      | cons z zs => simp [joinVec, joinSlot_assoc, ih]

theorem joinDual_assoc (a b c : AbsDual) :
    joinDual (joinDual a b) c = joinDual a (joinDual b c) := by
  cases a; cases b; cases c
  simp [joinDual, joinVec_assoc]

theorem returnClosedAbs_joinDual (mask : List Bool) (a b : AbsDual)
    (hlen : a.storage.length = b.storage.length)
    (ha : returnClosedAbs mask a) (hb : returnClosedAbs mask b) :
    returnClosedAbs mask (joinDual a b) := by
  intro i hsc
  simp only [joinDual]
  rw [getA_joinVec a.storage b.storage hlen i, ha i hsc, hb i hsc]
  rfl

end V2CfgScopedStorageSoundness
