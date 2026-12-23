/-
  V2 Kernel Design-Time Proof — Cyclic CFG / Loop Fixed-Point Soundness (F-5)
  ===========================================================================
  Extends T3 (acyclic trace soundness) to arbitrary loops with back-edges:
  Given a loop invariant `inv` satisfying:
    1. Entry compatibility: `compatState conc0 inv`
    2. Post-fixpoint (back-edge) condition: `leState (runAbs body inv) inv`
    3. Body acceptance: `acceptAbs body inv = true`
  Proves by induction on arbitrary iteration count `k : Nat` that:
    - Every concrete state after `k` iterations remains compatible with `inv`.
    - Every operation across ALL `k` iterations passes concrete availability checks.
    - Any post-loop continuation accepted from `inv` is also concrete-safe after `k` iterations.

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2CfgLoopFixpointSoundness

inductive ConcSlot where
  | empty
  | present
  deriving DecidableEq, Repr

inductive AbsSlot where
  | empty
  | present
  | maybe
  deriving DecidableEq, Repr

def leSlot : AbsSlot → AbsSlot → Prop
  | .empty, .empty => True
  | .present, .present => True
  | _, .maybe => True
  | _, _ => False

def compatSlot : ConcSlot → AbsSlot → Prop
  | .empty, .empty => True
  | .empty, .maybe => True
  | .present, .present => True
  | .present, .maybe => True
  | _, _ => False

inductive Op where
  | read (i : Nat)
  | move (i : Nat)
  | init (i : Nat)
  | drop (i : Nat)
  | replaceFrom (dst src : Nat)
  deriving DecidableEq, Repr

def getConc (st : List ConcSlot) (i : Nat) : ConcSlot := st.getD i .empty
def getAbs (st : List AbsSlot) (i : Nat) : AbsSlot := st.getD i .empty

def setList {α : Type} : List α → Nat → α → List α
  | [], _, _ => []
  | _ :: xs, 0, v => v :: xs
  | x :: xs, k + 1, v => x :: setList xs k v

def compatState (c : List ConcSlot) (a : List AbsSlot) : Prop :=
  c.length = a.length ∧ ∀ i, compatSlot (getConc c i) (getAbs a i)

def leState (a b : List AbsSlot) : Prop :=
  a.length = b.length ∧ ∀ i, leSlot (getAbs a i) (getAbs b i)

def checkConc (op : Op) (c : List ConcSlot) : Bool :=
  match op with
  | .read i => getConc c i == .present
  | .move i => getConc c i == .present
  | .init i => getConc c i == .empty
  | .drop i => getConc c i == .present
  | .replaceFrom _ src => getConc c src == .present

def checkAbs (op : Op) (a : List AbsSlot) : Bool :=
  match op with
  | .read i => getAbs a i == .present
  | .move i => getAbs a i == .present
  | .init i => getAbs a i == .empty
  | .drop i => getAbs a i == .present
  | .replaceFrom _ src => getAbs a src == .present

def stepConc (op : Op) (c : List ConcSlot) : List ConcSlot :=
  match op with
  | .read _ => c
  | .move i => setList c i .empty
  | .init i => setList c i .present
  | .drop i => setList c i .empty
  | .replaceFrom dst src => setList (setList c src .empty) dst .present

def stepAbs (op : Op) (a : List AbsSlot) : List AbsSlot :=
  match op with
  | .read _ => a
  | .move i => setList a i .empty
  | .init i => setList a i .present
  | .drop i => setList a i .empty
  | .replaceFrom dst src => setList (setList a src .empty) dst .present

def runConc : List Op → List ConcSlot → List ConcSlot
  | [], c => c
  | op :: ops, c => runConc ops (stepConc op c)

def runAbs : List Op → List AbsSlot → List AbsSlot
  | [], a => a
  | op :: ops, a => runAbs ops (stepAbs op a)

def acceptAbs : List Op → List AbsSlot → Bool
  | [], _ => true
  | op :: ops, a => checkAbs op a && acceptAbs ops (stepAbs op a)

def safeConc : List Op → List ConcSlot → Bool
  | [], _ => true
  | op :: ops, c => checkConc op c && safeConc ops (stepConc op c)

/-- Execute `k` iterations of concrete loop body `body` from state `c`. -/
def iterConc (body : List Op) : Nat → List ConcSlot → List ConcSlot
  | 0, c => c
  | k + 1, c => iterConc body k (runConc body c)

/-- Safety across all `k` concrete iterations of `body`. -/
def safeIterConc (body : List Op) : Nat → List ConcSlot → Bool
  | 0, _ => true
  | k + 1, c => safeConc body c && safeIterConc body k (runConc body c)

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

theorem compatSlot_le_trans (c : ConcSlot) (a b : AbsSlot)
    (hc : compatSlot c a) (hle : leSlot a b) : compatSlot c b := by
  cases c <;> cases a <;> cases b <;> simp [compatSlot, leSlot] at hc hle ⊢

theorem compatState_le_trans (c : List ConcSlot) (a b : List AbsSlot)
    (hc : compatState c a) (hle : leState a b) : compatState c b := by
  refine ⟨hc.1.trans hle.1, fun i => compatSlot_le_trans _ _ _ (hc.2 i) (hle.2 i)⟩

theorem setList_preserves_compat (c : List ConcSlot) (a : List AbsSlot)
    (i : Nat) (vc : ConcSlot) (va : AbsSlot)
    (hcomp : compatState c a) (hv : compatSlot vc va) :
    compatState (setList c i vc) (setList a i va) := by
  constructor
  · simp [setList_length, hcomp.1]
  · intro j
    unfold getConc getAbs
    rw [getD_setList, getD_setList, hcomp.1]
    split
    · exact hv
    · exact hcomp.2 j

theorem step_preserves_compat (op : Op) (c : List ConcSlot) (a : List AbsSlot)
    (hcomp : compatState c a) :
    compatState (stepConc op c) (stepAbs op a) := by
  cases op with
  | read _ => exact hcomp
  | move i => exact setList_preserves_compat c a i .empty .empty hcomp trivial
  | init i => exact setList_preserves_compat c a i .present .present hcomp trivial
  | drop i => exact setList_preserves_compat c a i .empty .empty hcomp trivial
  | replaceFrom dst src =>
    have h1 := setList_preserves_compat c a src .empty .empty hcomp trivial
    exact setList_preserves_compat _ _ dst .present .present h1 trivial

theorem run_preserves_compat (ops : List Op) (c : List ConcSlot) (a : List AbsSlot)
    (hcomp : compatState c a) :
    compatState (runConc ops c) (runAbs ops a) := by
  induction ops generalizing c a with
  | nil => exact hcomp
  | cons op rest ih =>
    exact ih (stepConc op c) (stepAbs op a) (step_preserves_compat op c a hcomp)

theorem checkAbs_sound (op : Op) (c : List ConcSlot) (a : List AbsSlot)
    (hcomp : compatState c a) (hchk : checkAbs op a = true) :
    checkConc op c = true := by
  cases op with
  | init i =>
    simp only [checkAbs, beq_iff_eq] at hchk
    have hc := hcomp.2 i
    rw [hchk] at hc
    cases hval : getConc c i
    · simp [checkConc, hval]
    · rw [hval] at hc; cases hc
  | read i | move i | drop i =>
    simp only [checkAbs, beq_iff_eq] at hchk
    have hc := hcomp.2 i
    rw [hchk] at hc
    cases hval : getConc c i
    · rw [hval] at hc; cases hc
    · simp [checkConc, hval]
  | replaceFrom _ src =>
    simp only [checkAbs, beq_iff_eq] at hchk
    have hc := hcomp.2 src
    rw [hchk] at hc
    cases hval : getConc c src
    · rw [hval] at hc; cases hc
    · simp [checkConc, hval]

theorem trace_sound (ops : List Op) (c : List ConcSlot) (a : List AbsSlot)
    (hcomp : compatState c a) (hacc : acceptAbs ops a = true) :
    safeConc ops c = true := by
  induction ops generalizing c a with
  | nil => rfl
  | cons op rest ih =>
    simp only [acceptAbs, Bool.and_eq_true] at hacc
    simp only [safeConc, Bool.and_eq_true]
    exact ⟨checkAbs_sound op c a hcomp hacc.1,
           ih (stepConc op c) (stepAbs op a) (step_preserves_compat op c a hcomp) hacc.2⟩

-- ============================================================================
-- Main F-5 Theorems: Unbounded Loop Fixed-Point Invariant & Back-Edge Soundness
-- ============================================================================

/-- Theorem 1: If `inv` is a post-fixpoint (`leState (runAbs body inv) inv`),
    then after ANY `k : Nat` iterations, the concrete state stays compatible with `inv`. -/
theorem loop_fixpoint_preserves_compat (body : List Op) (inv : List AbsSlot)
    (hfix : leState (runAbs body inv) inv) :
    ∀ k c, compatState c inv → compatState (iterConc body k c) inv := by
  intro k
  induction k with
  | zero => intro c hc; exact hc
  | succ k ih =>
    intro c hc
    have h1 : compatState (runConc body c) (runAbs body inv) :=
      run_preserves_compat body c inv hc
    have h2 : compatState (runConc body c) inv :=
      compatState_le_trans _ _ _ h1 hfix
    exact ih (runConc body c) h2

/-- Theorem 2 (F-5 Main): If `inv` is a post-fixpoint and `acceptAbs body inv = true`,
    then for EVERY iteration count `k : Nat`, all `k` iterations are concrete-safe. -/
theorem f5_loop_fixpoint_soundness (body : List Op) (inv : List AbsSlot)
    (hfix : leState (runAbs body inv) inv)
    (hacc : acceptAbs body inv = true) :
    ∀ k c, compatState c inv → safeIterConc body k c = true := by
  intro k
  induction k with
  | zero => intro _ _; rfl
  | succ k ih =>
    intro c hc
    simp only [safeIterConc, Bool.and_eq_true]
    have hsafe : safeConc body c = true := trace_sound body c inv hc hacc
    have hnext : compatState (runConc body c) inv :=
      compatState_le_trans _ _ _ (run_preserves_compat body c inv hc) hfix
    exact ⟨hsafe, ih (runConc body c) hnext⟩

/-- Theorem 3: After ANY `k` loop iterations, any post-loop continuation `tail`
    accepted from `inv` is also concrete-safe. -/
theorem f5_loop_exit_continuation_sound (body tail : List Op) (inv : List AbsSlot)
    (hfix : leState (runAbs body inv) inv)
    (htail : acceptAbs tail inv = true)
    (k : Nat) (c : List ConcSlot) (hc : compatState c inv) :
    safeConc tail (iterConc body k c) = true := by
  have hcomp_exit := loop_fixpoint_preserves_compat body inv hfix k c hc
  exact trace_sound tail (iterConc body k c) inv hcomp_exit htail

-- ============================================================================
-- Theorem 4–8: Preorder laws for `leSlot` / `leState` and nested-loop soundness
-- ============================================================================

theorem leSlot_refl (a : AbsSlot) : leSlot a a := by
  cases a <;> trivial

theorem leSlot_trans (a b c : AbsSlot) (hab : leSlot a b) (hbc : leSlot b c) :
    leSlot a c := by
  cases a <;> cases b <;> cases c <;> simp [leSlot] at hab hbc ⊢

theorem leState_refl (a : List AbsSlot) : leState a a :=
  ⟨rfl, fun i => leSlot_refl (getAbs a i)⟩

theorem leState_trans (a b c : List AbsSlot) (hab : leState a b) (hbc : leState b c) :
    leState a c :=
  ⟨hab.1.trans hbc.1, fun i => leSlot_trans _ _ _ (hab.2 i) (hbc.2 i)⟩

/-- After any `k` iterations of a loop body whose post-fixpoint stays within `outerInv`,
    running `m` iterations of an inner loop accepted under `outerInv` stays concrete-safe. -/
theorem f5_nested_loop_safe (outer inner : List Op) (inv : List AbsSlot)
    (houter : leState (runAbs outer inv) inv)
    (hinner_fix : leState (runAbs inner inv) inv)
    (hinner_acc : acceptAbs inner inv = true)
    (k m : Nat) (c : List ConcSlot) (hc : compatState c inv) :
    safeIterConc inner m (iterConc outer k c) = true := by
  have hcomp := loop_fixpoint_preserves_compat outer inv houter k c hc
  exact f5_loop_fixpoint_soundness inner inv hinner_fix hinner_acc m (iterConc outer k c) hcomp

-- ============================================================================
-- Theorem 9–15: Antisymmetry, length preservation, and iteration composition
-- ============================================================================

theorem leSlot_antisymm (a b : AbsSlot) (hab : leSlot a b) (hba : leSlot b a) : a = b := by
  cases a <;> cases b <;> simp [leSlot] at hab hba <;> rfl

theorem stepConc_preserves_length (op : Op) (c : List ConcSlot) :
    (stepConc op c).length = c.length := by
  cases op <;> simp [stepConc, setList_length]

theorem stepAbs_preserves_length (op : Op) (a : List AbsSlot) :
    (stepAbs op a).length = a.length := by
  cases op <;> simp [stepAbs, setList_length]

theorem runConc_preserves_length (ops : List Op) (c : List ConcSlot) :
    (runConc ops c).length = c.length := by
  induction ops generalizing c with
  | nil => rfl
  | cons op rest ih =>
    simp only [runConc, ih, stepConc_preserves_length]

theorem runAbs_preserves_length (ops : List Op) (a : List AbsSlot) :
    (runAbs ops a).length = a.length := by
  induction ops generalizing a with
  | nil => rfl
  | cons op rest ih =>
    simp only [runAbs, ih, stepAbs_preserves_length]

theorem iterConc_preserves_length (body : List Op) (k : Nat) (c : List ConcSlot) :
    (iterConc body k c).length = c.length := by
  induction k generalizing c with
  | zero => rfl
  | succ k ih =>
    simp only [iterConc, ih, runConc_preserves_length]

theorem iterConc_add (body : List Op) (k m : Nat) (c : List ConcSlot) :
    iterConc body (k + m) c = iterConc body m (iterConc body k c) := by
  induction k generalizing c with
  | zero => simp [iterConc]
  | succ k ih =>
    rw [Nat.succ_add]
    simp only [iterConc]
    exact ih (runConc body c)

theorem safeIterConc_add (body : List Op) (k m : Nat) (c : List ConcSlot) :
    safeIterConc body (k + m) c = (safeIterConc body k c && safeIterConc body m (iterConc body k c)) := by
  induction k generalizing c with
  | zero => simp [safeIterConc, iterConc]
  | succ k ih =>
    rw [Nat.succ_add]
    simp only [safeIterConc, iterConc, ih (runConc body c), Bool.and_assoc]

-- ============================================================================
-- Theorem 16–20: Right-unrolling, prefix/suffix safety, and invariant weakening
-- ============================================================================

theorem iterConc_succ_right (body : List Op) (k : Nat) (c : List ConcSlot) :
    iterConc body (k + 1) c = runConc body (iterConc body k c) := by
  rw [iterConc_add body k 1 c]
  rfl

theorem safeIterConc_succ_right (body : List Op) (k : Nat) (c : List ConcSlot) :
    safeIterConc body (k + 1) c =
      (safeIterConc body k c && safeConc body (iterConc body k c)) := by
  rw [safeIterConc_add body k 1 c]
  simp [safeIterConc]

theorem f5_loop_prefix_safe (body : List Op) (k m : Nat) (c : List ConcSlot)
    (hsafe : safeIterConc body (k + m) c = true) :
    safeIterConc body k c = true := by
  rw [safeIterConc_add, Bool.and_eq_true] at hsafe
  exact hsafe.1

theorem f5_loop_suffix_safe (body : List Op) (k m : Nat) (c : List ConcSlot)
    (hsafe : safeIterConc body (k + m) c = true) :
    safeIterConc body m (iterConc body k c) = true := by
  rw [safeIterConc_add, Bool.and_eq_true] at hsafe
  exact hsafe.2

theorem f5_loop_fixpoint_weaken (body : List Op) (inv1 inv2 : List AbsSlot)
    (hle : leState inv1 inv2)
    (hfix : leState (runAbs body inv2) inv2)
    (k : Nat) (c : List ConcSlot) (hc : compatState c inv1) :
    compatState (iterConc body k c) inv2 := by
  exact loop_fixpoint_preserves_compat body inv2 hfix k c (compatState_le_trans c inv1 inv2 hc hle)

end V2CfgLoopFixpointSoundness
