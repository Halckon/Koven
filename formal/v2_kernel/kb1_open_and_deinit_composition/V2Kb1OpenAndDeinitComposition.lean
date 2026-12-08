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
       - Action-driven execution of the transferred field cleanup order leaves zero live obligations.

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

def applyFieldDrop (dropId : Nat) : List FieldObligation → List FieldObligation
  | [] => []
  | f :: rest =>
    if f.id == dropId then { f with live := false } :: applyFieldDrop dropId rest
    else f :: applyFieldDrop dropId rest

def execFieldCleanup : List Nat → List FieldObligation → List FieldObligation
  | [], fs => fs
  | d :: ds, fs => execFieldCleanup ds (applyFieldDrop d fs)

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
-- Theorem 4–6: Mixed owned/direct-borrow obligation count & action-driven zero leaks
-- ============================================================================

/-- `open` creates live obligations ONLY for owned fields (direct-borrow fields contribute 0). -/
theorem open_live_obligations_eq_owned_fields (fs : List FieldKind) :
    liveFieldCount (openFieldObligations fs) = ownedFieldCount fs := by
  induction fs with
  | nil => rfl
  | cons f rest ih =>
    cases f <;> simp [openFieldObligations, liveFieldCount, ownedFieldCount, ih]

theorem execFieldCleanup_cons_dead (acts : List Nat) (f : FieldObligation) (rest : List FieldObligation)
    (hdead : f.live = false) :
    liveFieldCount (execFieldCleanup acts (f :: rest)) = liveFieldCount (execFieldCleanup acts rest) := by
  induction acts generalizing f rest with
  | nil => simp [execFieldCleanup, liveFieldCount, hdead]
  | cons a as ih =>
    simp only [execFieldCleanup]
    by_cases hid : (f.id == a) = true
    · have hs : applyFieldDrop a (f :: rest) = { f with live := false } :: applyFieldDrop a rest := by
        change (if f.id == a then { f with live := false } :: applyFieldDrop a rest else f :: applyFieldDrop a rest) = _
        simp [hid]
      rw [hs]
      exact ih { f with live := false } (applyFieldDrop a rest) rfl
    · have hs : applyFieldDrop a (f :: rest) = f :: applyFieldDrop a rest := by
        change (if f.id == a then { f with live := false } :: applyFieldDrop a rest else f :: applyFieldDrop a rest) = _
        simp [hid]
      rw [hs]
      exact ih f (applyFieldDrop a rest) hdead

theorem applyFieldDrop_comm (a b : Nat) (fs : List FieldObligation) :
    applyFieldDrop a (applyFieldDrop b fs) = applyFieldDrop b (applyFieldDrop a fs) := by
  induction fs with
  | nil => rfl
  | cons x xs ih =>
    by_cases h1 : (x.id == b) = true <;> by_cases h2 : (x.id == a) = true <;>
      simp [applyFieldDrop, h1, h2, ih]

theorem liveFieldCount_applyFieldDrop_le (d : Nat) (fs : List FieldObligation) :
    liveFieldCount (applyFieldDrop d fs) ≤ liveFieldCount fs := by
  induction fs with
  | nil => exact Nat.le_refl 0
  | cons x xs ih =>
    by_cases hx : (x.id == d) = true
    · have hs : applyFieldDrop d (x :: xs) = { x with live := false } :: applyFieldDrop d xs := by
        change (if x.id == d then { x with live := false } :: applyFieldDrop d xs else x :: applyFieldDrop d xs) = _
        simp [hx]
      rw [hs]
      simp only [liveFieldCount]
      cases x.live <;> simp <;> omega
    · have hs : applyFieldDrop d (x :: xs) = x :: applyFieldDrop d xs := by
        change (if x.id == d then { x with live := false } :: applyFieldDrop d xs else x :: applyFieldDrop d xs) = _
        simp [hx]
      rw [hs]
      simp only [liveFieldCount]
      omega

theorem liveFieldCount_execFieldCleanup_applyFieldDrop_le (d : Nat) (acts : List Nat) (fs : List FieldObligation) :
    liveFieldCount (execFieldCleanup acts (applyFieldDrop d fs)) ≤ liveFieldCount (execFieldCleanup acts fs) := by
  induction acts generalizing fs with
  | nil => exact liveFieldCount_applyFieldDrop_le d fs
  | cons a as ih =>
    simp only [execFieldCleanup]
    rw [applyFieldDrop_comm a d fs]
    exact ih (applyFieldDrop a fs)

/-- Action-driven cleanup of all fields produced by `open` leaves zero live obligations. -/
theorem open_field_cleanup_zero_leaks (fs : List FieldKind) :
    let obls := openFieldObligations fs
    liveFieldCount (execFieldCleanup (fieldCleanupOrder obls) obls) = 0 := by
  suffices ∀ obls : List FieldObligation, liveFieldCount (execFieldCleanup (fieldCleanupOrder obls) obls) = 0 from
    this (openFieldObligations fs)
  intro obls
  induction obls with
  | nil => rfl
  | cons f rest ih =>
    cases hl : f.live
    · simp only [fieldCleanupOrder, hl, Bool.false_eq_true, ↓reduceIte]
      rw [execFieldCleanup_cons_dead (fieldCleanupOrder rest) f rest hl]
      exact ih
    · simp only [fieldCleanupOrder, hl, ↓reduceIte, execFieldCleanup]
      have hhead : applyFieldDrop f.id (f :: rest) = { f with live := false } :: applyFieldDrop f.id rest := by
        change (if f.id == f.id then { f with live := false } :: applyFieldDrop f.id rest else f :: applyFieldDrop f.id rest) = _
        simp
      rw [hhead, execFieldCleanup_cons_dead (fieldCleanupOrder rest) _ _ rfl]
      have hle := liveFieldCount_execFieldCleanup_applyFieldDrop_le f.id (fieldCleanupOrder rest) rest
      omega

end V2Kb1OpenAndDeinitComposition
