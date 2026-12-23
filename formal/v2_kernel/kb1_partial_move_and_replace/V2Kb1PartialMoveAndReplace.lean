/-
  V2 Kernel Design-Time Proof — KB1 Partial Move (K23), `replace` (K26) & `deinit` Body (K24)
  ===========================================================================================
  Models field-level ownership obligations from:
    - docs/proposals/loan-kernel-calculus.md (§26 K23, §27 K24, §60 K26, §64, §73)
    - docs/proposals/drop-obligation-model.md (§2 D2/D8, §6.2)

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb1PartialMoveAndReplace

/-- Field-level presence vector: `true` = field currently owned/present, `false` = moved out. -/
abbrev FieldMask := List Bool

def getField (fs : FieldMask) (i : Nat) : Bool := fs.getD i false

def setField : FieldMask → Nat → Bool → FieldMask
  | [], _, _ => []
  | _ :: xs, 0, v => v :: xs
  | x :: xs, k + 1, v => x :: setField xs k v

/-- K8 partial: Whole-value use/borrow/move requires EVERY field to be present. -/
def allowWholeUse (fs : FieldMask) : Bool := fs.all id

/-- Remaining field drop obligations = number of fields still `true`. -/
def remainingDrops : FieldMask → Nat
  | [] => 0
  | true :: xs => 1 + remainingDrops xs
  | false :: xs => remainingDrops xs

/-- K23 / K24: Partial move of field `i` is allowed iff:
    - Either the type has no `deinit`, OR we are inside `deinit` body (where `this` owns its fields),
    - AND field `i` is currently present. -/
def allowPartialMove (hasDeinit inDeinitBody : Bool) (fs : FieldMask) (i : Nat) : Bool :=
  (!hasDeinit || inDeinitBody) && getField fs i

/-- Apply partial move on field `i`: sets slot `i` to `false`. -/
def applyPartialMove (fs : FieldMask) (i : Nat) : FieldMask :=
  setField fs i false

/-- K26 / D8: `replace p` requires the field type to have an `empty` value and the field
    to be currently present; it leaves the field present (holding the empty placeholder). -/
def allowReplace (hasEmpty : Bool) (fs : FieldMask) (i : Nat) : Bool :=
  hasEmpty && getField fs i

def applyReplace (fs : FieldMask) (i : Nat) : FieldMask :=
  setField fs i true

-- ============================================================================
-- Theorem 1–2: K23 / D2 / K24 `deinit` gate on partial move
-- ============================================================================

theorem k23_forbids_partial_move_outside_deinit (fs : FieldMask) (i : Nat) :
    allowPartialMove true false fs i = false := by
  rfl

theorem k24_allows_partial_move_inside_deinit_iff_present (hasDeinit : Bool) (fs : FieldMask) (i : Nat) :
    allowPartialMove hasDeinit true fs i = getField fs i := by
  cases hasDeinit <;> simp [allowPartialMove]

-- ============================================================================
-- Theorem 3–4: K8 partial whole-use blocking & exact drop-count decrement
-- ============================================================================

/-- Moving ANY valid field `i < fs.length` immediately blocks whole-value use (K8 partial). -/
theorem k8_partial_move_blocks_wholeUse (fs : FieldMask) (i : Nat) (hi : i < fs.length) :
    allowWholeUse (applyPartialMove fs i) = false := by
  unfold allowWholeUse applyPartialMove
  induction fs generalizing i with
  | nil => cases hi
  | cons f rest ih =>
    cases i with
    | zero => simp [setField]
    | succ k =>
      simp only [List.length_cons] at hi
      have hk : k < rest.length := Nat.lt_of_succ_lt_succ hi
      simp [setField, ih k hk]

/-- Moving a currently present field strictly decreases `remainingDrops` by exactly 1
    (guaranteeing moved fields are never double-dropped at scope/deinit exit). -/
theorem partial_move_decreases_remainingDrops (fs : FieldMask) (i : Nat)
    (hpres : getField fs i = true) :
    remainingDrops (applyPartialMove fs i) + 1 = remainingDrops fs := by
  unfold applyPartialMove
  induction fs generalizing i with
  | nil => simp [getField, List.getD] at hpres
  | cons f rest ih =>
    cases i with
    | zero =>
      simp only [getField, List.getD, List.get?_cons_zero, Option.getD_some] at hpres
      subst hpres
      simp only [setField, remainingDrops]
      omega
    | succ k =>
      simp only [getField, List.getD, List.get?_cons_succ] at hpres
      have hsub : getField rest k = true := by simpa [getField, List.getD] using hpres
      have hrec := ih k hsub
      cases f <;> simp only [setField, remainingDrops] <;> omega

-- ============================================================================
-- Theorem 5–8: K26 `replace` preservation & `all_moved` / reinit bounds
-- ============================================================================

theorem k26_replace_requires_empty (fs : FieldMask) (i : Nat) :
    allowReplace false fs i = false := rfl

/-- Applying `replace` on a present field is a no-op on the ownership mask:
    it preserves both `allowWholeUse` and `remainingDrops` (safe in loops and `deinit`). -/
theorem k26_replace_preserves_mask (fs : FieldMask) (i : Nat) (hpres : getField fs i = true) :
    applyReplace fs i = fs := by
  unfold applyReplace
  induction fs generalizing i with
  | nil => simp [getField, List.getD] at hpres
  | cons f rest ih =>
    cases i with
    | zero =>
      simp only [getField, List.getD, List.get?_cons_zero, Option.getD_some] at hpres
      subst hpres
      rfl
    | succ k =>
      simp only [getField, List.getD, List.get?_cons_succ] at hpres
      have hsub : getField rest k = true := by simpa [getField, List.getD] using hpres
      simp [setField, ih k hsub]

theorem all_moved_implies_zero_remainingDrops (n : Nat) :
    remainingDrops (List.replicate n false) = 0 := by
  induction n with
  | zero => rfl
  | succ k ih => simp [List.replicate_succ, remainingDrops, ih]

theorem whole_reinit_restores_wholeUse (n : Nat) :
    allowWholeUse (List.replicate n true) = true := by
  induction n with
  | zero => rfl
  | succ k ih => simp [allowWholeUse, List.replicate_succ] at ih ⊢

-- ============================================================================
-- Theorem 9–15: Length preservation, idempotence, commutativity, drop bound &
--               `replace` invariant preservation
-- ============================================================================

theorem setField_preserves_length (fs : FieldMask) (i : Nat) (v : Bool) :
    (setField fs i v).length = fs.length := by
  induction fs generalizing i with
  | nil => rfl
  | cons f rest ih =>
    cases i with
    | zero => rfl
    | succ k => simp [setField, ih k]

theorem applyPartialMove_preserves_length (fs : FieldMask) (i : Nat) :
    (applyPartialMove fs i).length = fs.length :=
  setField_preserves_length fs i false

theorem applyPartialMove_idem (fs : FieldMask) (i : Nat) :
    applyPartialMove (applyPartialMove fs i) i = applyPartialMove fs i := by
  unfold applyPartialMove
  induction fs generalizing i with
  | nil => rfl
  | cons f rest ih =>
    cases i with
    | zero => rfl
    | succ k => simp [setField, ih k]

theorem applyPartialMove_comm (fs : FieldMask) (i j : Nat) :
    applyPartialMove (applyPartialMove fs i) j = applyPartialMove (applyPartialMove fs j) i := by
  unfold applyPartialMove
  induction fs generalizing i j with
  | nil => rfl
  | cons f rest ih =>
    cases i with
    | zero =>
      cases j with
      | zero => rfl
      | succ l => rfl
    | succ k =>
      cases j with
      | zero => rfl
      | succ l => simp [setField, ih k l]

theorem remainingDrops_le_length (fs : FieldMask) :
    remainingDrops fs ≤ fs.length := by
  induction fs with
  | nil => simp [remainingDrops]
  | cons f rest ih =>
    cases f <;> simp [remainingDrops] <;> omega

theorem applyReplace_preserves_wholeUse (fs : FieldMask) (i : Nat)
    (hpres : getField fs i = true) :
    allowWholeUse (applyReplace fs i) = allowWholeUse fs := by
  rw [k26_replace_preserves_mask fs i hpres]

theorem applyReplace_preserves_remainingDrops (fs : FieldMask) (i : Nat)
    (hpres : getField fs i = true) :
    remainingDrops (applyReplace fs i) = remainingDrops fs := by
  rw [k26_replace_preserves_mask fs i hpres]

-- ============================================================================
-- Theorem 16–20: Read-after-write, no double partial-move, no replace-after-move,
--                frame preservation, and exact zero-drop characterization
-- ============================================================================

theorem getField_setField (fs : FieldMask) (i j : Nat) (v : Bool) :
    getField (setField fs i v) j =
      if i = j ∧ i < fs.length then v else getField fs j := by
  unfold getField
  induction fs generalizing i j with
  | nil => simp [setField, List.getD]
  | cons f rest ih =>
    cases i with
    | zero =>
      cases j with
      | zero => simp [setField, List.getD]
      | succ j' => simp [setField, List.getD]
    | succ i' =>
      cases j with
      | zero => simp [setField, List.getD]
      | succ j' =>
        simp only [setField, List.getD, List.get?_cons_succ, List.length_cons]
        have h := ih i' j'
        simp only [List.getD] at h
        rw [h]
        by_cases heq : i' = j' ∧ i' < rest.length
        · have h1 : Nat.succ i' = Nat.succ j' ∧ Nat.succ i' < rest.length + 1 :=
            ⟨congrArg Nat.succ heq.1, Nat.succ_lt_succ heq.2⟩
          simp [heq, h1]
        · have h2 : ¬(Nat.succ i' = Nat.succ j' ∧ Nat.succ i' < rest.length + 1) := by
            intro h
            exact heq ⟨Nat.succ.inj h.1, Nat.lt_of_succ_lt_succ h.2⟩
          simp [heq, h2]

theorem allowPartialMove_false_after_move (hasDeinit inDeinitBody : Bool)
    (fs : FieldMask) (i : Nat) :
    allowPartialMove hasDeinit inDeinitBody (applyPartialMove fs i) i = false := by
  unfold allowPartialMove applyPartialMove
  rw [getField_setField]
  by_cases hi : i < fs.length
  · simp [hi]
  · have hnone : getField fs i = false := by
      simp [getField, List.getD, List.getElem?_eq_none (Nat.le_of_not_lt hi)]
    simp [hi, hnone]

theorem allowReplace_false_after_move (hasEmpty : Bool) (fs : FieldMask) (i : Nat) :
    allowReplace hasEmpty (applyPartialMove fs i) i = false := by
  unfold allowReplace applyPartialMove
  rw [getField_setField]
  by_cases hi : i < fs.length
  · simp [hi]
  · have hnone : getField fs i = false := by
      simp [getField, List.getD, List.getElem?_eq_none (Nat.le_of_not_lt hi)]
    simp [hi, hnone]

theorem applyPartialMove_preserves_other_field (fs : FieldMask) (i j : Nat) (hne : i ≠ j) :
    getField (applyPartialMove fs i) j = getField fs j := by
  unfold applyPartialMove
  rw [getField_setField]
  simp [hne]

theorem remainingDrops_zero_iff_all_false (fs : FieldMask) :
    remainingDrops fs = 0 ↔ fs.all (fun b => !b) = true := by
  induction fs with
  | nil => simp [remainingDrops]
  | cons f rest ih =>
    cases f <;> simp [remainingDrops, ih]

end V2Kb1PartialMoveAndReplace
