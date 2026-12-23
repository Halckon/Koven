/-
  V2 Kernel Design-Time Proof — Acyclic Path Soundness (T3) & Path Witness Necessity (T4)
  =======================================================================================
  Models abstract vs concrete slot execution and proves:
    - T3: If abstract slot analysis accepts a sequence of ownership operations
      (Read / Move / Init / Drop / ReplaceFrom), then every compatible concrete
      execution passes every runtime availability check without failing.
    - T4: Per-slot 3-valued abstraction is NOT slot-separable — joining
      `(present, present)` and `(empty, empty)` yields `(maybe, maybe)`, which
      is also compatible with `(present, empty)`, proving that `ReplaceFrom`
      requires a path witness when both sides are `maybe`.

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2CfgAcyclicSoundness

/-- Concrete runtime slot state (either empty or present). -/
inductive ConcSlot where
  | empty
  | present
  deriving DecidableEq, Repr

/-- Abstract 3-valued slot state. -/
inductive AbsSlot where
  | empty
  | present
  | maybe
  deriving DecidableEq, Repr

def joinSlot : AbsSlot → AbsSlot → AbsSlot
  | .empty, .empty => .empty
  | .present, .present => .present
  | _, _ => .maybe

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

/-- Operations on slot index `i` (or `dst, src` for `replaceFrom`). -/
inductive Op where
  | read (i : Nat)
  | move (i : Nat)
  | init (i : Nat)
  | drop (i : Nat)
  | replaceFrom (dst src : Nat)
  deriving DecidableEq, Repr

def getConc (st : List ConcSlot) (i : Nat) : ConcSlot :=
  st.getD i .empty

def getAbs (st : List AbsSlot) (i : Nat) : AbsSlot :=
  st.getD i .empty

def setList {α : Type} : List α → Nat → α → List α
  | [], _, _ => []
  | _ :: xs, 0, v => v :: xs
  | x :: xs, k + 1, v => x :: setList xs k v

def compatState (c : List ConcSlot) (a : List AbsSlot) : Prop :=
  c.length = a.length ∧ ∀ i, compatSlot (getConc c i) (getAbs a i)

/-- Concrete availability check: `read`/`move`/`drop` require `present`; `init` requires `empty`
    (rejecting double initialization); `replaceFrom dst src` requires `src = present`. -/
def checkConc (op : Op) (c : List ConcSlot) : Bool :=
  match op with
  | .read i => getConc c i == .present
  | .move i => getConc c i == .present
  | .init i => getConc c i == .empty
  | .drop i => getConc c i == .present
  | .replaceFrom _ src => getConc c src == .present

/-- Abstract availability check: rejects `maybe` at every check (`present` for read/move/drop/replaceFrom,
    `empty` for `init`). -/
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

/-- Abstract trace acceptance along an arbitrary straight-line / acyclic path. -/
def acceptAbs : List Op → List AbsSlot → Bool
  | [], _ => true
  | op :: ops, a => checkAbs op a && acceptAbs ops (stepAbs op a)

/-- Concrete trace safety: every operation passes `checkConc` along the path. -/
def safeConc : List Op → List ConcSlot → Bool
  | [], _ => true
  | op :: ops, c => checkConc op c && safeConc ops (stepConc op c)

-- ============================================================================
-- Helper lemmas for `setList` and `getD`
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

-- ============================================================================
-- Theorem 1–4: T3 — Check soundness, step preservation, and full trace soundness
-- ============================================================================

theorem compat_present_forces_conc (c : ConcSlot) (h : compatSlot c .present) :
    c = .present := by
  cases c <;> simp [compatSlot] at h <;> rfl

theorem compat_empty_forces_conc (c : ConcSlot) (h : compatSlot c .empty) :
    c = .empty := by
  cases c <;> simp [compatSlot] at h <;> rfl

theorem checkAbs_sound (op : Op) (c : List ConcSlot) (a : List AbsSlot)
    (hcomp : compatState c a) (hchk : checkAbs op a = true) :
    checkConc op c = true := by
  cases op with
  | init i =>
    simp only [checkAbs, beq_iff_eq] at hchk
    have hc := hcomp.2 i
    rw [hchk] at hc
    have heeq := compat_empty_forces_conc (getConc c i) hc
    simp [checkConc, heeq]
  | read i | move i | drop i =>
    simp only [checkAbs, beq_iff_eq] at hchk
    have hc := hcomp.2 i
    rw [hchk] at hc
    have hpeq := compat_present_forces_conc (getConc c i) hc
    simp [checkConc, hpeq]
  | replaceFrom dst src =>
    simp only [checkAbs, beq_iff_eq] at hchk
    have hc := hcomp.2 src
    rw [hchk] at hc
    have hpeq := compat_present_forces_conc (getConc c src) hc
    simp [checkConc, hpeq]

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

/-- T3 Main Theorem: Any acyclic operation trace accepted by abstract analysis is safe
    under EVERY compatible concrete initial state. -/
theorem t3_acyclic_trace_soundness (ops : List Op) (c : List ConcSlot) (a : List AbsSlot)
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
-- Theorem 5: T4 — Per-slot join is NOT separable (path witness is necessary)
-- ============================================================================

/-- T4 Counterexample: Joining path A `(present, present)` and path B `(empty, empty)`
    produces per-slot abstract state `[maybe, maybe]`, which is ALSO compatible with
    the impossible cross-state `[present, empty]` (where exactly one slot is empty).
    Therefore per-slot abstraction cannot distinguish "both empty" from "exactly one empty". -/
theorem t4_per_slot_not_separable :
    let joined : List AbsSlot := [joinSlot .present .empty, joinSlot .present .empty]
    joined = [.maybe, .maybe] ∧
    compatState [.present, .present] joined ∧
    compatState [.empty, .empty] joined ∧
    compatState [.present, .empty] joined := by
  refine ⟨rfl, ?_, ?_, ?_⟩
  · refine ⟨rfl, fun i => ?_⟩
    cases i with
    | zero => trivial
    | succ i' =>
      cases i' with
      | zero => trivial
      | succ _ => trivial
  · refine ⟨rfl, fun i => ?_⟩
    cases i with
    | zero => trivial
    | succ i' =>
      cases i' with
      | zero => trivial
      | succ _ => trivial
  · refine ⟨rfl, fun i => ?_⟩
    cases i with
    | zero => trivial
    | succ i' =>
      cases i' with
      | zero => trivial
      | succ _ => trivial

/-- For distinct move-only slots, a successful ReplaceFrom fills the destination.
    During diagnostic recovery a missing RHS preserves the old destination. -/
def recoveredTarget (path : ConcSlot × ConcSlot) : Bool :=
  path.1 == .present || path.2 == .present

def pairJoin (a b : ConcSlot × ConcSlot) : AbsSlot × AbsSlot :=
  let lift := fun s : ConcSlot => if s == .present then AbsSlot.present else .empty
  (joinSlot (lift a.1) (lift b.1), joinSlot (lift a.2) (lift b.2))

/-- No query on the two joined slots alone decides whether the destination
    remains available on both paths after recovery. -/
theorem t4_recovery_needs_correlation :
    ¬ ∃ f : AbsSlot × AbsSlot → Bool, ∀ a b,
        f (pairJoin a b) = (recoveredTarget a && recoveredTarget b) := by
  rintro ⟨f, h⟩
  have same : f (.maybe, .maybe) = false := h (.present, .present) (.empty, .empty)
  have opposite : f (.maybe, .maybe) = true := h (.present, .empty) (.empty, .present)
  rw [same] at opposite
  contradiction

-- ============================================================================
-- Theorem 6–10: Semilattice laws for `joinSlot` and soundness bounds for `compatSlot`
-- ============================================================================

theorem joinSlot_comm (a b : AbsSlot) : joinSlot a b = joinSlot b a := by
  cases a <;> cases b <;> rfl

theorem joinSlot_assoc (a b c : AbsSlot) :
    joinSlot (joinSlot a b) c = joinSlot a (joinSlot b c) := by
  cases a <;> cases b <;> cases c <;> rfl

theorem joinSlot_idem (a : AbsSlot) : joinSlot a a = a := by
  cases a <;> rfl

theorem compatSlot_join_left (c : ConcSlot) (a b : AbsSlot) (h : compatSlot c a) :
    compatSlot c (joinSlot a b) := by
  cases c <;> cases a <;> cases b <;> simp [compatSlot, joinSlot] at h ⊢

theorem compatSlot_join_right (c : ConcSlot) (a b : AbsSlot) (h : compatSlot c b) :
    compatSlot c (joinSlot a b) := by
  rw [joinSlot_comm]
  exact compatSlot_join_left c b a h

-- ============================================================================
-- Theorem 11–17: Partial-order laws for `leSlot`, `joinSlot` LUB, monotonicity,
--                and state length preservation
-- ============================================================================

theorem leSlot_refl (a : AbsSlot) : leSlot a a := by
  cases a <;> trivial

theorem leSlot_antisymm (a b : AbsSlot) (hab : leSlot a b) (hba : leSlot b a) : a = b := by
  cases a <;> cases b <;> simp [leSlot] at hab hba <;> rfl

theorem leSlot_trans (a b c : AbsSlot) (hab : leSlot a b) (hbc : leSlot b c) :
    leSlot a c := by
  cases a <;> cases b <;> cases c <;> simp [leSlot] at hab hbc ⊢

theorem joinSlot_lub (a b c : AbsSlot) (ha : leSlot a c) (hb : leSlot b c) :
    leSlot (joinSlot a b) c := by
  cases a <;> cases b <;> cases c <;> simp [leSlot, joinSlot] at ha hb ⊢

theorem compatSlot_le_mono (c : ConcSlot) (a b : AbsSlot)
    (hc : compatSlot c a) (hle : leSlot a b) : compatSlot c b := by
  cases c <;> cases a <;> cases b <;> simp [compatSlot, leSlot] at hc hle ⊢

theorem stepConc_preserves_length (op : Op) (c : List ConcSlot) :
    (stepConc op c).length = c.length := by
  cases op <;> simp [stepConc, setList_length]

theorem stepAbs_preserves_length (op : Op) (a : List AbsSlot) :
    (stepAbs op a).length = a.length := by
  cases op <;> simp [stepAbs, setList_length]

-- ============================================================================
-- Theorem 18–23: Top absorption, empty-trace laws & empty-state compatibility
-- ============================================================================

theorem joinSlot_maybe_left (a : AbsSlot) : joinSlot .maybe a = .maybe := by
  cases a <;> rfl

theorem joinSlot_maybe_right (a : AbsSlot) : joinSlot a .maybe = .maybe := by
  cases a <;> rfl

theorem acceptAbs_nil (a : List AbsSlot) : acceptAbs [] a = true := rfl

theorem safeConc_nil (c : List ConcSlot) : safeConc [] c = true := rfl

theorem checkAbs_read_move_drop_eq (i : Nat) (a : List AbsSlot) :
    checkAbs (.read i) a = checkAbs (.move i) a ∧
    checkAbs (.move i) a = checkAbs (.drop i) a := by
  exact ⟨rfl, rfl⟩

theorem compatState_refl_empty (n : Nat) :
    compatState (List.replicate n .empty) (List.replicate n .empty) := by
  refine ⟨by simp, fun i => ?_⟩
  unfold getConc getAbs List.getD
  by_cases h : i < n
  · simp [List.getElem?_replicate, h, compatSlot]
  · have hge : n ≤ i := Nat.le_of_not_lt h
    simp [List.getElem?_eq_none, hge, compatSlot]

end V2CfgAcyclicSoundness
