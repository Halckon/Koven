/-
  V2 Kernel Design-Time Proof — KB1 `open` + `deinit` Body + Mixed Owned/Borrow Field Composition
  ===============================================================================================
  Models:
    1. K24 & K25 `open this as f_1, ..., f_k` admission (§39–§59, §74 Z36.lk):
       - Requires member of the type, `own this`, type declares `deinit`, NOT inside `deinit`
         body itself (K24), NOT `cell` (K19), and NOT `carrier` (K25).
       - Concrete `local` `deinit` receivers ARE allowed (§74 Z36.lk).
    2. Mixed owned vs direct-borrow (`&`) field obligation transfer (§59 Z21.lk):
       - `open` disarms outer `deinit` (0 outer runs) and creates drop obligations ONLY for
         owned fields (direct-borrow fields carry 0 drop obligations, preventing spurious V1 leaks).
       - Checked action-driven execution of the transferred field cleanup order consumes exactly
         ONE live matching field per drop action (rejecting double-drop via `Option` and never
         masking duplicate IDs), leaving zero live obligations.

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb1OpenAndDeinitComposition

structure OpenReceiverMeta where
  isMember : Bool
  isOwnedThis : Bool
  hasDeinit : Bool
  inDeinitBody : Bool
  isCell : Bool
  isCarrier : Bool
  isLocal : Bool
  deriving DecidableEq, Repr

/-- K24 / K25 receiver `open` admission gate (note: `isLocal` is explicitly permitted per §74). -/
def allowOpenReceiver (m : OpenReceiverMeta) : Bool :=
  m.isMember && m.isOwnedThis && m.hasDeinit && !m.inDeinitBody && !m.isCell && !m.isCarrier

/-- Field kind inside a destructured `open` receiver (§59 Z21.lk). -/
inductive FieldKind where
  | ownedField (id : Nat)
  | directBorrowField (id : Nat)
  deriving DecidableEq, Repr

structure FieldObligation where
  id : Nat
  live : Bool
  deriving DecidableEq, Repr

/-- Translate receiver fields into post-`open` field obligations:
    - `ownedField id` becomes a live obligation `{ id, live := true }`.
    - `directBorrowField id` becomes a non-obligation `{ id, live := false }` (no V1 leak). -/
def openFieldObligations : List FieldKind → List FieldObligation
  | [] => []
  | .ownedField id :: rest => { id := id, live := true } :: openFieldObligations rest
  | .directBorrowField id :: rest => { id := id, live := false } :: openFieldObligations rest

def ownedFieldCount : List FieldKind → Nat
  | [] => 0
  | .ownedField _ :: rest => 1 + ownedFieldCount rest
  | .directBorrowField _ :: rest => ownedFieldCount rest

def liveFieldCount : List FieldObligation → Nat
  | [] => 0
  | f :: rest => (if f.live then 1 else 0) + liveFieldCount rest

def fieldCleanupOrder : List FieldObligation → List Nat
  | [] => []
  | f :: rest => if f.live then f.id :: fieldCleanupOrder rest else fieldCleanupOrder rest

/-- Checked single-field drop: consumes ONLY the first currently live matching field,
    returning `none` on double-drop or unknown ID (never masks duplicate field IDs). -/
def applyFieldDrop (dropId : Nat) : List FieldObligation → Option (List FieldObligation)
  | [] => none
  | f :: rest =>
    if f.id == dropId && f.live then some ({ f with live := false } :: rest)
    else match applyFieldDrop dropId rest with
      | some rest' => some (f :: rest')
      | none => none

def execFieldCleanup : List Nat → List FieldObligation → Option (List FieldObligation)
  | [], fs => some fs
  | d :: ds, fs =>
    match applyFieldDrop d fs with
    | some fs' => execFieldCleanup ds fs'
    | none => none

-- ============================================================================
-- Theorem 1–3: K24 / K25 receiver admission & §74 `local` permission
-- ============================================================================

theorem k24_forbids_open_inside_deinit (m : OpenReceiverMeta) (h : m.inDeinitBody = true) :
    allowOpenReceiver m = false := by
  cases m; simp_all [allowOpenReceiver]

theorem k25_forbids_open_on_cell_or_carrier (m : OpenReceiverMeta)
    (h : m.isCell = true ∨ m.isCarrier = true) :
    allowOpenReceiver m = false := by
  cases m; cases h <;> simp_all [allowOpenReceiver]

theorem k25_allows_open_on_local_member_owned_deinit (isLocal : Bool) :
    allowOpenReceiver
      { isMember := true, isOwnedThis := true, hasDeinit := true,
        inDeinitBody := false, isCell := false, isCarrier := false, isLocal := isLocal } = true := by
  rfl

-- ============================================================================
-- Private helper lemmas for checked field cleanup
-- ============================================================================

private theorem applyFieldDrop_cons_dead (d : Nat) (f : FieldObligation) (rest : List FieldObligation)
    (hdead : f.live = false) :
    applyFieldDrop d (f :: rest) =
      match applyFieldDrop d rest with
      | some rest' => some (f :: rest')
      | none => none := by
  simp [applyFieldDrop, hdead]

private theorem execFieldCleanup_cons_dead (acts : List Nat) (f : FieldObligation)
    (rest : List FieldObligation) (hdead : f.live = false) :
    execFieldCleanup acts (f :: rest) =
      match execFieldCleanup acts rest with
      | some rest' => some (f :: rest')
      | none => none := by
  induction acts generalizing rest with
  | nil => rfl
  | cons a as ih =>
    simp only [execFieldCleanup, applyFieldDrop_cons_dead a f rest hdead]
    cases h : applyFieldDrop a rest with
    | none => rfl
    | some rest' => exact ih rest'

-- ============================================================================
-- Theorem 4–6: Mixed owned/direct-borrow obligation count & checked action-driven cleanup
-- ============================================================================

/-- `open` creates live obligations ONLY for owned fields (direct-borrow fields contribute 0). -/
theorem open_live_obligations_eq_owned_fields (fs : List FieldKind) :
    liveFieldCount (openFieldObligations fs) = ownedFieldCount fs := by
  induction fs with
  | nil => rfl
  | cons f rest ih =>
    cases f <;> simp [openFieldObligations, liveFieldCount, ownedFieldCount, ih]

/-- Every successful `applyFieldDrop` decreases `liveFieldCount` by EXACTLY 1
    (rejecting double-drops and duplicate-ID masking). -/
theorem applyFieldDrop_decrements_liveFieldCount_by_one (d : Nat) (fs fs' : List FieldObligation)
    (h : applyFieldDrop d fs = some fs') :
    liveFieldCount fs' + 1 = liveFieldCount fs := by
  induction fs generalizing fs' with
  | nil => simp [applyFieldDrop] at h
  | cons f rest ih =>
    unfold applyFieldDrop at h
    by_cases hm : (f.id == d && f.live) = true
    · simp only [hm, ↓reduceIte, Option.some.injEq] at h
      subst h
      have hlive : f.live = true := (Bool.and_eq_true _ _ ▸ hm).2
      simp [liveFieldCount, hlive]
      omega
    · simp only [hm, Bool.false_eq_true, ↓reduceIte] at h
      cases hr : applyFieldDrop d rest with
      | none => simp [hr] at h
      | some rest' =>
        simp only [hr, Option.some.injEq] at h
        subst h
        have hrec := ih rest' hr
        simp only [liveFieldCount]
        omega

/-- Checked action-driven cleanup of all fields produced by `open` succeeds (0 double-drops)
    and leaves zero live obligations. -/
theorem open_field_cleanup_zero_leaks (fs : List FieldKind) :
    let obls := openFieldObligations fs
    ∃ after, execFieldCleanup (fieldCleanupOrder obls) obls = some after ∧
      liveFieldCount after = 0 := by
  suffices ∀ obls : List FieldObligation,
      ∃ after, execFieldCleanup (fieldCleanupOrder obls) obls = some after ∧
        liveFieldCount after = 0 from
    this (openFieldObligations fs)
  intro obls
  induction obls with
  | nil => exact ⟨[], rfl, rfl⟩
  | cons f rest ih =>
    rcases ih with ⟨rest', hexec, hzero⟩
    cases hl : f.live
    · refine ⟨f :: rest', ?_, ?_⟩
      · simp only [fieldCleanupOrder, hl, Bool.false_eq_true, ↓reduceIte]
        rw [execFieldCleanup_cons_dead (fieldCleanupOrder rest) f rest hl, hexec]
      · simp [liveFieldCount, hl, hzero]
    · refine ⟨{ f with live := false } :: rest', ?_, ?_⟩
      · simp only [fieldCleanupOrder, hl, ↓reduceIte, execFieldCleanup]
        have hhead : applyFieldDrop f.id (f :: rest) = some ({ f with live := false } :: rest) := by
          simp [applyFieldDrop, hl]
        rw [hhead]
        dsimp only
        rw [execFieldCleanup_cons_dead (fieldCleanupOrder rest) { f with live := false } rest rfl, hexec]
      · simp [liveFieldCount, hzero]

-- ============================================================================
-- Theorem 7–13: `isLocal` invariance, length/count bounds, and exact multi-step
--               field cleanup accounting
-- ============================================================================

theorem allowOpenReceiver_ignores_isLocal (m : OpenReceiverMeta) (b : Bool) :
    allowOpenReceiver { m with isLocal := b } = allowOpenReceiver m := by
  cases m; rfl

theorem openFieldObligations_length (fs : List FieldKind) :
    (openFieldObligations fs).length = fs.length := by
  induction fs with
  | nil => rfl
  | cons f rest ih => cases f <;> simp [openFieldObligations, ih]

theorem ownedFieldCount_le_length (fs : List FieldKind) :
    ownedFieldCount fs ≤ fs.length := by
  induction fs with
  | nil => simp [ownedFieldCount]
  | cons f rest ih => cases f <;> simp [ownedFieldCount] <;> omega

theorem liveFieldCount_le_length (obls : List FieldObligation) :
    liveFieldCount obls ≤ obls.length := by
  induction obls with
  | nil => simp [liveFieldCount]
  | cons f rest ih =>
    cases h : f.live <;> simp [liveFieldCount, h] <;> omega

theorem fieldCleanupOrder_length_eq_liveFieldCount (obls : List FieldObligation) :
    (fieldCleanupOrder obls).length = liveFieldCount obls := by
  induction obls with
  | nil => rfl
  | cons f rest ih =>
    cases h : f.live <;> simp [fieldCleanupOrder, liveFieldCount, h, ih] <;> omega

theorem applyFieldDrop_preserves_length (d : Nat) (fs fs' : List FieldObligation)
    (h : applyFieldDrop d fs = some fs') :
    fs'.length = fs.length := by
  induction fs generalizing fs' with
  | nil => simp [applyFieldDrop] at h
  | cons f rest ih =>
    unfold applyFieldDrop at h
    by_cases hm : (f.id == d && f.live) = true
    · simp only [hm, ↓reduceIte, Option.some.injEq] at h
      subst h
      rfl
    · simp only [hm, Bool.false_eq_true, ↓reduceIte] at h
      cases hr : applyFieldDrop d rest with
      | none => simp [hr] at h
      | some rest' =>
        simp only [hr, Option.some.injEq] at h
        subst h
        simp [ih rest' hr]

theorem execFieldCleanup_decrements_liveFieldCount (acts : List Nat) (fs fs' : List FieldObligation)
    (h : execFieldCleanup acts fs = some fs') :
    liveFieldCount fs' + acts.length = liveFieldCount fs := by
  induction acts generalizing fs with
  | nil =>
    simp only [execFieldCleanup, Option.some.injEq] at h
    subst h
    simp
  | cons a rest ih =>
    unfold execFieldCleanup at h
    cases hd : applyFieldDrop a fs with
    | none => simp [hd] at h
    | some mid =>
      simp only [hd] at h
      have h1 := applyFieldDrop_decrements_liveFieldCount_by_one a fs mid hd
      have h2 := ih mid h
      simp only [List.length_cons]
      omega

-- ============================================================================
-- Theorem 14–19: Required positive admission predicates & list-append homomorphisms
-- ============================================================================

theorem allowOpenReceiver_requires_member (m : OpenReceiverMeta) (h : m.isMember = false) :
    allowOpenReceiver m = false := by
  cases m; simp_all [allowOpenReceiver]

theorem allowOpenReceiver_requires_ownedThis (m : OpenReceiverMeta) (h : m.isOwnedThis = false) :
    allowOpenReceiver m = false := by
  cases m; simp_all [allowOpenReceiver]

theorem allowOpenReceiver_requires_hasDeinit (m : OpenReceiverMeta) (h : m.hasDeinit = false) :
    allowOpenReceiver m = false := by
  cases m; simp_all [allowOpenReceiver]

theorem openFieldObligations_append (a b : List FieldKind) :
    openFieldObligations (a ++ b) = openFieldObligations a ++ openFieldObligations b := by
  induction a with
  | nil => rfl
  | cons f rest ih => cases f <;> simp [openFieldObligations, ih]

theorem ownedFieldCount_append (a b : List FieldKind) :
    ownedFieldCount (a ++ b) = ownedFieldCount a + ownedFieldCount b := by
  induction a with
  | nil => simp [ownedFieldCount]
  | cons f rest ih => cases f <;> simp [ownedFieldCount, ih, Nat.add_assoc]

theorem liveFieldCount_append (a b : List FieldObligation) :
    liveFieldCount (a ++ b) = liveFieldCount a + liveFieldCount b := by
  induction a with
  | nil => simp [liveFieldCount]
  | cons f rest ih =>
    cases h : f.live <;> simp [liveFieldCount, h, ih, Nat.add_assoc]

end V2Kb1OpenAndDeinitComposition
